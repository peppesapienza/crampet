//! `AgentToolServer` end to end over HTTP, with an MCP client (`AgentToolServerTests`).

mod support;

use std::collections::HashMap;

use crampet_agent_tools::{AgentTool, AgentToolServer, SecretScope, ToolOutput};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::Deserialize;
use serde_json::{Value, json};
use support::{Client, post_initialize};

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
    let server = AgentToolServer::default();
    let endpoint = server
        .open_session(
            vec![echo(), fail(), picture()],
            SecretScope::default(),
            None,
        )
        .await
        .unwrap();
    assert!(endpoint.url.starts_with("http://127.0.0.1:"));
    assert!(
        endpoint
            .url
            .ends_with(&format!("/mcp/{}", endpoint.session_id))
    );

    let client = Client::connected(&endpoint).await;
    let tools = client.list_tools().await;
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["echo", "fail", "picture"]);
    assert_eq!(tools[0]["inputSchema"]["additionalProperties"], false);

    let echoed = client.call_tool("echo", json!({"text": "hi"})).await;
    assert_eq!(echoed.content, [json!({"type": "text", "text": "hi"})]);
    assert!(!echoed.is_error());

    let failed = client.call_tool("fail", json!({})).await;
    assert!(failed.is_error());
    assert!(failed.text().contains("TARGET_NOT_FOUND"));

    let invalid = client.call_tool("echo", json!({"text": 3})).await;
    assert!(invalid.is_error());

    let unknown = client.call_tool("nope", json!({})).await;
    assert!(unknown.is_error());

    let picture = client.call_tool("picture", json!({})).await;
    assert_eq!(
        picture.content.last(),
        Some(&json!({"type": "image", "data": "AQID", "mimeType": "image/png"}))
    );
    server.stop().await;
}

#[tokio::test]
async fn sessions_are_isolated_by_path_and_token() {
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

    assert_eq!(post_initialize(&first.url, Some(&first.token)).await, 200);
    assert_eq!(post_initialize(&first.url, Some(&second.token)).await, 401);
    assert_eq!(post_initialize(&first.url, None).await, 401);
    let elsewhere = format!("{}/x", first.url.rsplit_once('/').unwrap().0);
    assert_eq!(post_initialize(&elsewhere, None).await, 404);

    server.close_session(&first);
    assert_eq!(post_initialize(&first.url, Some(&first.token)).await, 404);
    assert_eq!(post_initialize(&second.url, Some(&second.token)).await, 200);
    server.stop().await;
}

#[tokio::test]
async fn a_client_can_initialize_a_session_again() {
    // Each `claude` invocation of a resumed Operator connects anew to the same endpoint.
    let server = AgentToolServer::default();
    let endpoint = server
        .open_session(vec![echo()], SecretScope::default(), None)
        .await
        .unwrap();
    for text in ["first", "second"] {
        let client = Client::connected(&endpoint).await;
        let echoed = client.call_tool("echo", json!({"text": text})).await;
        assert_eq!(echoed.content, [json!({"type": "text", "text": text})]);
    }
    server.stop().await;
}

#[tokio::test]
async fn printing_an_endpoint_never_shows_its_token() {
    let server = AgentToolServer::default();
    let endpoint = server
        .open_session(vec![echo()], SecretScope::default(), None)
        .await
        .unwrap();
    for printed in [
        endpoint.to_string(),
        format!("{endpoint:?}"),
        format!("{endpoint:#?}"),
    ] {
        assert!(!printed.contains(&endpoint.token), "{printed}");
    }
    server.stop().await;
}

#[tokio::test]
async fn duplicate_tool_names_are_rejected() {
    let server = AgentToolServer::default();
    let error = server
        .open_session(vec![echo(), echo()], SecretScope::default(), None)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
}

#[test]
fn schema_must_be_an_object() {
    let made = AgentTool::new("x", "", "[]", |_: HashMap<String, Value>| async {
        Ok(ToolOutput::text(""))
    });
    assert!(made.is_err());
}
