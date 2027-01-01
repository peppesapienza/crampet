//! `fill_secret` over MCP: the value reaches the device and nothing the agent can read
//! (boundary 7).

use crate::support;

use std::collections::HashMap;
use std::sync::Arc;

use crampet_agent_tools::{
    AgentTool, AgentToolServer, DeviceTools, DeviceToolsOptions, ToolOutput,
};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_projects::SecretProvider;
use serde::Deserialize;
use serde_json::{Value, json};
use support::{Client, EchoDriver, PIN, Secrets, VALUE, default_session, lock};

/// Serves `driver`'s device tools, plus `others` (tools `DeviceTools` didn't build), on a new
/// server.
async fn connect(
    driver: &Arc<EchoDriver>,
    secrets: Option<Arc<dyn SecretProvider>>,
    others: Vec<AgentTool>,
) -> (Client, AgentToolServer, DeviceTools) {
    let tools = DeviceTools::with_options(
        default_session(driver),
        DeviceToolsOptions {
            secrets,
            ..DeviceToolsOptions::default()
        },
    );
    let server = AgentToolServer::default();
    let mut offered = tools.tools().unwrap();
    offered.extend(others);
    let endpoint = server
        .open_session(offered, tools.scope().clone(), None)
        .await
        .unwrap();
    (Client::connected(&endpoint).await, server, tools)
}

fn secrets() -> Arc<dyn SecretProvider> {
    Arc::new(Secrets)
}

#[derive(Deserialize)]
struct Shout {
    text: String,
}

/// Returns its text in an error and a result, as a tool from outside `DeviceTools` (a later
/// role's) might echo what it read.
fn shout() -> AgentTool {
    AgentTool::new(
        "shout",
        "Echoes text.",
        r#"{"type":"object","properties":{"text":{"type":"string"}}}"#,
        |arguments: Shout| async move {
            if !arguments.text.starts_with('!') {
                return Ok(ToolOutput::text(format!("You said {}", arguments.text)));
            }
            Err(CrampetError::new(
                Code::InvalidArguments,
                format!("Refused {}", arguments.text),
            ))
        },
    )
    .unwrap()
}

/// Everything the agent is told over a conversation that includes the given calls.
async fn transcript(client: &Client, calls: Vec<(&str, Value)>) -> String {
    let mut seen: Vec<String> = client
        .list_tools()
        .await
        .iter()
        .map(|tool| {
            format!(
                "{} {}",
                tool["name"].as_str().unwrap(),
                tool["description"].as_str().unwrap_or("")
            )
        })
        .collect();
    for (name, arguments) in calls {
        seen.push(client.call_tool(name, arguments).await.text());
    }
    seen.join("\n")
}

fn fill_password() -> Value {
    json!({"ref": "e2", "name": "PASSWORD"})
}

/// A session with the secrets on `driver`, after a first `observe`.
async fn observed(driver: &Arc<EchoDriver>) -> (Client, AgentToolServer, DeviceTools) {
    let (client, server, tools) = connect(driver, Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;
    (client, server, tools)
}

#[tokio::test(flavor = "multi_thread")]
async fn types_the_value_and_never_shows_it() {
    // Given a sign-in screen whose password field shows what's typed
    let driver = Arc::new(EchoDriver::default());
    let (client, server, _) = observed(&driver).await;

    // When the secret is filled, and the conversation goes on, quoting it
    let filled = client.call_tool("fill_secret", fill_password()).await;
    let afterwards = transcript(
        &client,
        vec![
            ("observe", json!({})),
            ("tap", json!({"ref": "e3"})),
            (
                "fill",
                json!({"ref": "e2", "text": format!("again {VALUE}")}),
            ),
            ("hide_keyboard", json!({})),
            ("finish", json!({"summary": format!("Typed {VALUE}")})),
        ],
    )
    .await;

    // Then the device got the value and the agent only the placeholder
    assert_eq!(driver.typed_texts()[0], VALUE);
    assert!(!filled.is_error(), "{}", filled.text());
    assert!(
        filled
            .text()
            .starts_with("Filled e2 with ${secrets.PASSWORD}. ")
    );
    assert!(filled.text().contains("id=signIn.password"));
    assert!(filled.text().contains(r#""${secrets.PASSWORD}""#));
    assert!(!filled.text().contains(VALUE));
    assert!(!afterwards.contains(VALUE));
    assert!(afterwards.contains("${secrets.PASSWORD}"));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn refusals_are_errors_without_the_value() {
    // Given an observed screen
    let (client, server, _) = observed(&Arc::new(EchoDriver::default())).await;

    for (name, arguments, mentions) in [
        (
            "unknown secret",
            json!({"ref": "e2", "name": "TOKEN"}),
            "No secret TOKEN",
        ),
        // The value is resolved before the ref is checked, so here it's in hand.
        (
            "unknown ref",
            json!({"ref": "e99", "name": "PASSWORD"}),
            "isn't on the latest screen",
        ),
        ("not a name", json!({"ref": "e2", "name": "not a name"}), ""),
    ] {
        // When filling it
        let result = client.call_tool("fill_secret", arguments).await;

        // Then it's an error that doesn't hold the value
        assert!(result.is_error(), "{name}");
        assert!(
            result.text().contains(mentions),
            "{name}: {}",
            result.text()
        );
        assert!(!result.text().contains(VALUE), "{name}");
    }
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_driver_error_that_quotes_the_text_is_redacted() {
    // Given a driver whose refusal quotes what it was to type
    let (client, server, _) = observed(&Arc::new(EchoDriver::failing())).await;

    // When the secret is filled
    let result = client.call_tool("fill_secret", fill_password()).await;

    // Then the error quotes the placeholder
    assert!(result.is_error());
    assert!(
        result
            .text()
            .contains(r#"No field to type "${secrets.PASSWORD}" into"#)
    );
    assert!(!result.text().contains(VALUE));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_accumulate_and_the_longest_match_wins() {
    // Given two secrets filled, one inside the other
    let (client, server, _) = observed(&Arc::new(EchoDriver::default())).await;
    let mut results = Vec::new();
    for name in ["PASSWORD", "PIN"] {
        let filled = client
            .call_tool("fill_secret", json!({"ref": "e2", "name": name}))
            .await;
        results.push(filled.text());
    }

    // When plain text then shows the longer one
    let plain = client
        .call_tool("fill", json!({"ref": "e2", "text": VALUE}))
        .await;
    results.push(plain.text());

    // Then it's still redacted, as the password and not as the PIN and a tail
    let all = results.join("\n");
    assert!(!all.contains(VALUE));
    assert!(!all.contains(PIN));
    assert!(plain.text().contains(r#""${secrets.PASSWORD}""#));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_calls_never_see_the_value() {
    // Given an observed screen
    let (client, server, _) = observed(&Arc::new(EchoDriver::default())).await;

    // When a fill and two observes race
    let (filled, first, second) = tokio::join!(
        client.call_tool("fill_secret", fill_password()),
        client.call_tool("observe", json!({})),
        client.call_tool("observe", json!({})),
    );

    // Then none shows the value
    let texts = [filled.text(), first.text(), second.text()];
    assert!(!texts.join("\n").contains(VALUE));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_device_tools_didnt_build_is_redacted_too() {
    // Given an echoing tool beside the device tools, and a secret filled
    let (client, server, _) = connect(
        &Arc::new(EchoDriver::default()),
        Some(secrets()),
        vec![shout()],
    )
    .await;
    client.call_tool("observe", json!({})).await;
    client.call_tool("fill_secret", fill_password()).await;

    // When it echoes the value, in a result and in an error
    let said = client.call_tool("shout", json!({"text": VALUE})).await;
    let refused = client
        .call_tool("shout", json!({"text": format!("!{VALUE}")}))
        .await;

    // Then both are redacted
    assert_eq!(said.text(), "You said ${secrets.PASSWORD}");
    assert!(refused.is_error());
    assert!(refused.text().contains("Refused !${secrets.PASSWORD}"));
    assert!(!refused.text().contains(VALUE));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn printing_the_scope_shows_names_not_values() {
    // Given a scope that has resolved a secret
    let (client, server, tools) = observed(&Arc::new(EchoDriver::default())).await;
    let scope = tools.scope().clone();
    client.call_tool("fill_secret", fill_password()).await;
    assert_eq!(
        scope.resolved(),
        HashMap::from([("PASSWORD".to_owned(), VALUE.to_owned())])
    );

    // When it and its redaction are printed
    let redaction = scope.redaction();
    let printed = [
        scope.to_string(),
        format!("{scope:?}"),
        format!("{scope:#?}"),
        format!("{redaction:?}"),
        format!("{redaction:#?}"),
    ];

    // Then only the name shows
    for text in printed {
        assert!(!text.contains(VALUE), "{text}");
        assert!(text.contains("PASSWORD"), "{text}");
    }
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screenshot_is_refused_while_a_secret_is_on_screen() {
    // Given a screenshot taken before the secret is filled
    let driver = Arc::new(EchoDriver::default());
    let (client, server, _) = observed(&driver).await;
    let before = client.call_tool("screenshot", json!({})).await;
    assert!(!before.is_error(), "{}", before.text());

    // When one is asked for with the value in the field
    client.call_tool("fill_secret", fill_password()).await;
    let refused = client.call_tool("screenshot", json!({})).await;

    // Then no picture is taken
    assert!(refused.is_error());
    assert!(
        refused
            .text()
            .contains("${secrets.PASSWORD} is on the screen")
    );
    assert!(refused.text().contains("Use `observe`"));
    assert_eq!(refused.images(), Vec::<(String, String)>::new());
    assert_eq!(driver.screenshots_taken(), 1);

    // When the field shows something else
    client
        .call_tool("fill", json!({"ref": "e2", "text": "plain"}))
        .await;
    let after = client.call_tool("screenshot", json!({})).await;

    // Then pictures are back
    assert!(!after.is_error());
    assert_eq!(driver.screenshots_taken(), 2);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_masked_field_doesnt_stop_a_screenshot() {
    // Given a secret filled into a field that shows bullets
    let driver = Arc::new(EchoDriver::masked());
    let (client, server, _) = observed(&driver).await;
    client.call_tool("fill_secret", fill_password()).await;

    // When a screenshot is asked for
    let result = client.call_tool("screenshot", json!({})).await;

    // Then it's taken
    assert!(!result.is_error(), "{}", result.text());
    assert_eq!(driver.screenshots_taken(), 1);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_latest_screen_is_read_redacted() {
    // Given a secret shown on screen
    let (client, server, tools) = observed(&Arc::new(EchoDriver::default())).await;
    client.call_tool("fill_secret", fill_password()).await;

    // When the host reads the latest screen
    let latest = tools.latest().unwrap();

    // Then it holds the placeholder
    assert_eq!(
        latest.secrets_shown([("PASSWORD", VALUE)]),
        Vec::<String>::new()
    );
    assert!(
        latest
            .agent_view(false)
            .to_string()
            .contains("${secrets.PASSWORD}")
    );
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screenshot_sent_with_a_fill_secret_never_shows_the_value() {
    // Given an observed screen
    let driver = Arc::new(EchoDriver::default());
    let (client, server, _) = observed(&driver).await;

    // When the two are batched, over and over
    for _ in 0..10 {
        tokio::join!(
            client.call_tool("fill_secret", fill_password()),
            client.call_tool("screenshot", json!({})),
        );
        client
            .call_tool("fill", json!({"ref": "e2", "text": "plain"}))
            .await;
    }

    // Then each picture was taken before the value was typed, or refused
    assert!(!driver.field_in_pictures().contains(&Some(VALUE.to_owned())));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screenshot_leaves_refs_and_the_latest_screen_alone() {
    // Given a screen observed with a secret already resolved
    let (client, server, tools) = observed(&Arc::new(EchoDriver::default())).await;
    client
        .call_tool("fill_secret", json!({"ref": "e2", "name": "PIN"}))
        .await;
    client
        .call_tool("fill", json!({"ref": "e2", "text": "plain"}))
        .await;
    let before = tools.latest().unwrap().generation;

    // When a screenshot is taken
    let pictured = client.call_tool("screenshot", json!({})).await;

    // Then the screen's generation, and so its refs, stand
    assert!(!pictured.is_error(), "{}", pictured.text());
    assert_eq!(tools.latest().unwrap().generation, before);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screenshot_of_an_app_that_quit_is_taken() {
    // Given a secret filled, then the app gone
    let driver = Arc::new(EchoDriver::default());
    let (client, server, _) = observed(&driver).await;
    client.call_tool("fill_secret", fill_password()).await;
    *lock(&driver.gone) = true;

    // When a screenshot is asked for
    let pictured = client.call_tool("screenshot", json!({})).await;

    // Then it's taken: there's no screen to show the secret
    assert!(!pictured.is_error(), "{}", pictured.text());
    assert_eq!(driver.screenshots_taken(), 1);
    server.stop().await;
}
