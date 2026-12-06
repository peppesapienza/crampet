//! `fill_secret` over MCP: the value reaches the device and nothing the agent can read
//! (boundary 7) (`FillSecretTests`).

mod support;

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

#[tokio::test(flavor = "multi_thread")]
async fn types_the_value_and_never_shows_it() {
    let driver = Arc::new(EchoDriver::default());
    let (client, server, _) = connect(&driver, Some(secrets()), vec![]).await;

    client.call_tool("observe", json!({})).await;
    let filled = client.call_tool("fill_secret", fill_password()).await;
    assert!(!filled.is_error(), "{}", filled.text());
    assert!(
        filled
            .text()
            .starts_with("Filled e2 with ${secrets.PASSWORD}. ")
    );
    // The field echoes what was typed, and the agent sees the placeholder instead.
    assert!(filled.text().contains("id=signIn.password"));
    assert!(filled.text().contains(r#""${secrets.PASSWORD}""#));
    assert_eq!(driver.typed_texts(), [VALUE]);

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
    assert!(!afterwards.contains(VALUE));
    assert!(afterwards.contains("${secrets.PASSWORD}"));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn refusals_are_errors_without_the_value() {
    let (client, server, _) =
        connect(&Arc::new(EchoDriver::default()), Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;

    let unknown_name = client
        .call_tool("fill_secret", json!({"ref": "e2", "name": "TOKEN"}))
        .await;
    assert!(unknown_name.is_error());
    assert!(unknown_name.text().contains("No secret TOKEN"));

    // The value is resolved before the ref is checked, so this is the case where it's in hand.
    let unknown_ref = client
        .call_tool("fill_secret", json!({"ref": "e99", "name": "PASSWORD"}))
        .await;
    assert!(unknown_ref.is_error());
    assert!(unknown_ref.text().contains("isn't on the latest screen"));

    let bad_name = client
        .call_tool("fill_secret", json!({"ref": "e2", "name": "not a name"}))
        .await;
    assert!(bad_name.is_error());

    let all = unknown_name.text() + &unknown_ref.text() + &bad_name.text();
    assert!(!all.contains(VALUE));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_driver_error_that_quotes_the_text_is_redacted() {
    let (client, server, _) =
        connect(&Arc::new(EchoDriver::failing()), Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;

    let result = client.call_tool("fill_secret", fill_password()).await;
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
async fn the_tool_is_offered_only_with_a_provider() {
    let (client, server, _) = connect(&Arc::new(EchoDriver::default()), None, vec![]).await;
    assert!(
        !client
            .tool_names()
            .await
            .contains(&"fill_secret".to_owned())
    );
    server.stop().await;

    let (with_secrets, other, _) =
        connect(&Arc::new(EchoDriver::default()), Some(secrets()), vec![]).await;
    assert!(
        with_secrets
            .tool_names()
            .await
            .contains(&"fill_secret".to_owned())
    );
    other.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_accumulate_and_the_longest_match_wins() {
    let (client, server, _) =
        connect(&Arc::new(EchoDriver::default()), Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;

    let mut results = Vec::new();
    for name in ["PASSWORD", "PIN"] {
        let filled = client
            .call_tool("fill_secret", json!({"ref": "e2", "name": name}))
            .await;
        results.push(filled.text());
    }
    // The second secret doesn't forget the first: plain text that shows the password is still
    // redacted, as the password and not as the PIN followed by the rest of it.
    let plain = client
        .call_tool("fill", json!({"ref": "e2", "text": VALUE}))
        .await;
    results.push(plain.text());

    let all = results.join("\n");
    assert!(!all.contains(VALUE));
    assert!(!all.contains(PIN));
    assert!(plain.text().contains(r#""${secrets.PASSWORD}""#));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_calls_never_see_the_value() {
    let (client, server, _) =
        connect(&Arc::new(EchoDriver::default()), Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;

    let (filled, observed, observed_again) = tokio::join!(
        client.call_tool("fill_secret", fill_password()),
        client.call_tool("observe", json!({})),
        client.call_tool("observe", json!({})),
    );
    let texts = [filled.text(), observed.text(), observed_again.text()];
    assert!(!texts.join("\n").contains(VALUE));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_device_tools_didnt_build_is_redacted_too() {
    let (client, server, _) = connect(
        &Arc::new(EchoDriver::default()),
        Some(secrets()),
        vec![shout()],
    )
    .await;
    client.call_tool("observe", json!({})).await;
    client.call_tool("fill_secret", fill_password()).await;

    let said = client.call_tool("shout", json!({"text": VALUE})).await;
    assert_eq!(said.text(), "You said ${secrets.PASSWORD}");
    let refused = client
        .call_tool("shout", json!({"text": format!("!{VALUE}")}))
        .await;
    assert!(refused.is_error());
    assert!(refused.text().contains("Refused !${secrets.PASSWORD}"));
    assert!(!refused.text().contains(VALUE));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn printing_the_scope_shows_names_not_values() {
    let (client, server, tools) =
        connect(&Arc::new(EchoDriver::default()), Some(secrets()), vec![]).await;
    let scope = tools.scope().clone();
    client.call_tool("observe", json!({})).await;
    client.call_tool("fill_secret", fill_password()).await;
    assert_eq!(
        scope.resolved(),
        HashMap::from([("PASSWORD".to_owned(), VALUE.to_owned())])
    );

    let redaction = scope.redaction();
    let printed = [
        scope.to_string(),
        format!("{scope:?}"),
        format!("{scope:#?}"),
        format!("{redaction:?}"),
        format!("{redaction:#?}"),
    ];
    for text in printed {
        assert!(!text.contains(VALUE), "{text}");
        assert!(text.contains("PASSWORD"), "{text}");
    }
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screenshot_is_refused_while_a_secret_is_on_screen() {
    let driver = Arc::new(EchoDriver::default());
    let (client, server, _) = connect(&driver, Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;

    let before = client.call_tool("screenshot", json!({})).await;
    assert!(!before.is_error(), "{}", before.text());
    assert_eq!(driver.screenshots_taken(), 1);

    client.call_tool("fill_secret", fill_password()).await;
    let refused = client.call_tool("screenshot", json!({})).await;
    assert!(refused.is_error());
    assert!(
        refused
            .text()
            .contains("${secrets.PASSWORD} is on the screen")
    );
    assert!(refused.text().contains("Use `observe`"));
    assert_eq!(refused.images(), Vec::<(String, String)>::new());
    assert_eq!(driver.screenshots_taken(), 1);

    // Once the field shows something else, pictures are back.
    client
        .call_tool("fill", json!({"ref": "e2", "text": "plain"}))
        .await;
    let after = client.call_tool("screenshot", json!({})).await;
    assert!(!after.is_error());
    assert_eq!(driver.screenshots_taken(), 2);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_masked_field_doesnt_stop_a_screenshot() {
    let driver = Arc::new(EchoDriver::masked());
    let (client, server, _) = connect(&driver, Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;
    client.call_tool("fill_secret", fill_password()).await;

    let result = client.call_tool("screenshot", json!({})).await;
    assert!(!result.is_error(), "{}", result.text());
    assert_eq!(driver.screenshots_taken(), 1);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_latest_screen_is_read_redacted() {
    let (client, server, tools) =
        connect(&Arc::new(EchoDriver::default()), Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;
    client.call_tool("fill_secret", fill_password()).await;

    let latest = tools.latest().unwrap();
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
    let driver = Arc::new(EchoDriver::default());
    let (client, server, _) = connect(&driver, Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;

    // Batched, in either order: the picture is taken before the value is typed, or refused.
    for _ in 0..10 {
        tokio::join!(
            client.call_tool("fill_secret", fill_password()),
            client.call_tool("screenshot", json!({})),
        );
        client
            .call_tool("fill", json!({"ref": "e2", "text": "plain"}))
            .await;
    }
    assert!(!driver.field_in_pictures().contains(&Some(VALUE.to_owned())));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screenshot_leaves_refs_and_the_latest_screen_alone() {
    let (client, server, tools) =
        connect(&Arc::new(EchoDriver::default()), Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;
    client
        .call_tool("fill_secret", json!({"ref": "e2", "name": "PIN"}))
        .await;
    client
        .call_tool("fill", json!({"ref": "e2", "text": "plain"}))
        .await;
    let before = tools.latest().unwrap().generation;

    let pictured = client.call_tool("screenshot", json!({})).await;
    assert!(!pictured.is_error(), "{}", pictured.text());
    assert_eq!(tools.latest().unwrap().generation, before);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screenshot_of_an_app_that_quit_is_taken() {
    let driver = Arc::new(EchoDriver::default());
    let (client, server, _) = connect(&driver, Some(secrets()), vec![]).await;
    client.call_tool("observe", json!({})).await;
    client.call_tool("fill_secret", fill_password()).await;
    *lock(&driver.gone) = true;

    let pictured = client.call_tool("screenshot", json!({})).await;
    assert!(!pictured.is_error(), "{}", pictured.text());
    assert_eq!(driver.screenshots_taken(), 1);
    server.stop().await;
}
