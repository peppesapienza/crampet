//! The device tools over MCP, on a scripted two-screen app: Welcome, then Sign in.

use crate::support;

use std::sync::Arc;

use crampet_agent_tools::{AgentToolServer, DeviceTools};
use crampet_device_test_support::{Element, ScriptedDriver};
use crampet_primitives::Role;
use serde_json::json;
use support::{Client, default_session, serve};

async fn welcome() -> (Client, AgentToolServer) {
    let driver = Arc::new(ScriptedDriver::new(vec![
        vec![
            Element::new(Role::Button, "Button")
                .identifier("welcome.signIn")
                .label("Sign in"),
        ],
        vec![Element::new(Role::TextField, "TextField").identifier("signIn.email")],
    ]));
    serve(&DeviceTools::new(default_session(&driver)), None).await
}

#[tokio::test(flavor = "multi_thread")]
async fn offers_the_device_tools_without_secrets_or_relaunch_by_default() {
    // Given tools with no secret provider, relauncher or recorder
    let (client, server) = welcome().await;

    // When they're listed
    let names = client.tool_names().await;

    // Then these are the ones, in order
    assert_eq!(
        names,
        [
            "observe",
            "tap",
            "fill",
            "hide_keyboard",
            "ask_user",
            "finish",
            "screenshot",
            "long_press",
            "scroll",
            "swipe",
            "back",
            "handle_alert",
            "wait_for",
        ]
    );
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn actions_return_the_settled_screen_and_stale_refs_are_errors() {
    // Given an observed Welcome screen
    let (client, server) = welcome().await;
    let observed = client.call_tool("observe", json!({})).await;
    assert!(
        observed
            .text()
            .contains(r#"e2 [button] "Sign in" id=welcome.signIn"#)
    );

    // When its button is tapped, then tapped again by the old ref
    let tapped = client.call_tool("tap", json!({"ref": "e2"})).await;
    let stale = client.call_tool("tap", json!({"ref": "e2"})).await;

    // Then the tap returns the next screen, and the old ref is refused
    assert!(!tapped.is_error());
    assert!(tapped.text().starts_with("Tapped e2. The screen changed:"));
    assert!(tapped.text().contains("e4 [textField] id=signIn.email"));
    assert!(stale.is_error());
    assert!(stale.text().contains("isn't on the latest screen"));
    let filled = client
        .call_tool("fill", json!({"ref": "e4", "text": "qa@example.com"}))
        .await;
    assert!(!filled.is_error());
    server.stop().await;
}
