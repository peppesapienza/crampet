//! `AgentToolServer` end to end over HTTP, with an MCP client.

use crate::support;

use std::collections::HashMap;

use crampet_agent_tools::{AgentTool, AgentToolServer, SecretScope, ToolEndpoint, ToolOutput};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::Deserialize;
use serde_json::{Value, json};
use support::{Client, post_initialize};

/// A server with one session offering `tools`, and a client connected to it.
async fn connected(tools: Vec<AgentTool>) -> (AgentToolServer, ToolEndpoint, Client) {
    let server = AgentToolServer::default();
    let endpoint = server
        .open_session(tools, SecretScope::default(), None)
        .await
        .unwrap();
    let client = Client::connected(&endpoint).await;
    (server, endpoint, client)
}

#[derive(Deserialize)]
struct EchoArguments {
    text: String,
}

fn echo() -> AgentTool {
    AgentTool::new(
        "echo",
        "Returns the text it's given.",
        r#"{"type":"object","properties":{"text":{"type":"string"}},"required":["text"],
            "additionalProperties":false}"#,
        |arguments: EchoArguments| async move { Ok(ToolOutput::text(arguments.text)) },
    )
    .unwrap()
}

fn fail() -> AgentTool {
    AgentTool::new(
        "fail",
        "Always fails.",
        r#"{"type":"object"}"#,
        |_: HashMap<String, String>| async {
            Err(
                CrampetError::new(Code::TargetNotFound, "No element matches")
                    .with_hint("Call observe"),
            )
        },
    )
    .unwrap()
}

fn picture() -> AgentTool {
    AgentTool::new(
        "picture",
        "Returns an image.",
        r#"{"type":"object"}"#,
        |_: HashMap<String, String>| async {
            Ok(ToolOutput::text("A pixel").with_image(vec![1, 2, 3], "image/png"))
        },
    )
    .unwrap()
}

#[tokio::test]
async fn serves_tools_to_an_mcp_client() {
    // Given a session with three tools
    let (server, endpoint, client) = connected(vec![echo(), fail(), picture()]).await;

    // When the client lists them and calls two
    let tools = client.list_tools().await;
    let echoed = client.call_tool("echo", json!({"text": "hi"})).await;
    let pictured = client.call_tool("picture", json!({})).await;

    // Then they're served on the session's own loopback URL
    assert!(endpoint.url.starts_with("http://127.0.0.1:"));
    assert!(
        endpoint
            .url
            .ends_with(&format!("/mcp/{}", endpoint.session_id))
    );
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["echo", "fail", "picture"]);
    assert_eq!(tools[0]["inputSchema"]["additionalProperties"], false);
    assert_eq!(echoed.content, [json!({"type": "text", "text": "hi"})]);
    assert!(!echoed.is_error());
    assert_eq!(
        pictured.content.last(),
        Some(&json!({"type": "image", "data": "AQID", "mimeType": "image/png"}))
    );
    server.stop().await;
}

#[tokio::test]
async fn a_call_that_fails_is_an_error_result() {
    // Given a session with a working tool and a failing one
    let (server, _, client) = connected(vec![echo(), fail()]).await;

    for (name, tool, arguments, mentions) in [
        ("the tool fails", "fail", json!({}), "TARGET_NOT_FOUND"),
        ("wrong arguments", "echo", json!({"text": 3}), "echo"),
        ("unknown tool", "nope", json!({}), "nope"),
    ] {
        // When it's called
        let result = client.call_tool(tool, arguments).await;

        // Then the agent reads why, as a result
        assert!(result.is_error(), "{name}");
        assert!(
            result.text().contains(mentions),
            "{name}: {}",
            result.text()
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn sessions_are_isolated_by_path_and_token() {
    // Given two sessions on one server
    let server = AgentToolServer::default();
    let first = server
        .open_session(vec![echo()], SecretScope::default(), None)
        .await
        .unwrap();
    let second = server
        .open_session(vec![fail()], SecretScope::default(), None)
        .await
        .unwrap();
    let port = |url: &str| url.split('/').nth(2).unwrap().to_owned();
    assert_eq!(port(&first.url), port(&second.url));
    assert_ne!(first.token, second.token);
    let elsewhere = format!("{}/x", first.url.rsplit_once('/').unwrap().0);

    for (name, url, token, status) in [
        ("its own token", &first.url, Some(&first.token), 200),
        ("another's token", &first.url, Some(&second.token), 401),
        ("no token", &first.url, None, 401),
        ("no such session", &elsewhere, None, 404),
    ] {
        // When / Then the request is let in or not
        let got = post_initialize(url, token.map(String::as_str)).await;
        assert_eq!(got, status, "{name}");
    }

    // When the first is closed
    server.close_session(&first);

    // Then only it is gone
    assert_eq!(post_initialize(&first.url, Some(&first.token)).await, 404);
    assert_eq!(post_initialize(&second.url, Some(&second.token)).await, 200);
    server.stop().await;
}

#[tokio::test]
async fn a_client_can_initialize_a_session_again() {
    // Given a session already used once: each `claude` of a resumed Operator connects anew
    let (server, endpoint, _) = connected(vec![echo()]).await;

    // When another client connects and calls
    let again = Client::connected(&endpoint).await;
    let echoed = again.call_tool("echo", json!({"text": "second"})).await;

    // Then it's served
    assert_eq!(echoed.content, [json!({"type": "text", "text": "second"})]);
    server.stop().await;
}

#[tokio::test]
async fn printing_an_endpoint_never_shows_its_token() {
    // Given an endpoint
    let (server, endpoint, _) = connected(vec![echo()]).await;

    // When it's printed every way
    let printed = [
        endpoint.to_string(),
        format!("{endpoint:?}"),
        format!("{endpoint:#?}"),
    ];

    // Then the token isn't there
    for text in printed {
        assert!(!text.contains(&endpoint.token), "{text}");
    }
    server.stop().await;
}

#[tokio::test]
async fn a_tool_that_cant_be_offered_is_refused() {
    // Given a schema that isn't an object, and a name offered twice
    let not_an_object = AgentTool::new("x", "", "[]", |_: HashMap<String, Value>| async {
        Ok(ToolOutput::text(""))
    });
    let twice = AgentToolServer::default()
        .open_session(vec![echo(), echo()], SecretScope::default(), None)
        .await;

    // When / Then both are invalid arguments
    assert_eq!(not_an_object.unwrap_err().code, Code::InvalidArguments);
    assert_eq!(twice.unwrap_err().code, Code::InvalidArguments);
}
