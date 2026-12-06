//! The device tools over MCP, on a scripted two-screen app: Welcome, then Sign in
//! (`DeviceToolsTests`).

mod support;

use std::sync::Arc;

use crampet_agent_tools::{DeviceTools, TurnEnd};
use crampet_device_test_support::{Element, ScriptedDriver};
use crampet_primitives::Role;
use serde_json::json;
use support::{default_session, serve};

#[tokio::test(flavor = "multi_thread")]
async fn actions_return_the_settled_screen_and_stale_refs_are_errors() {
    let driver = Arc::new(ScriptedDriver::new(vec![
        vec![
            Element::new(Role::Button, "Button")
                .identifier("welcome.signIn")
                .label("Sign in"),
        ],
        vec![Element::new(Role::TextField, "TextField").identifier("signIn.email")],
    ]));
    let tools = DeviceTools::new(default_session(&driver));
    let (client, server) = serve(&tools, None).await;

    assert_eq!(
        client.tool_names().await,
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

    let welcome = client.call_tool("observe", json!({})).await;
    assert!(
        welcome
            .text()
            .contains(r#"e2 [button] "Sign in" id=welcome.signIn"#)
    );

    let tapped = client.call_tool("tap", json!({"ref": "e2"})).await;
    assert!(!tapped.is_error());
    assert!(tapped.text().starts_with("Tapped e2. The screen changed:"));
    assert!(tapped.text().contains("e4 [textField] id=signIn.email"));

    let stale = client.call_tool("tap", json!({"ref": "e2"})).await;
    assert!(stale.is_error());
    assert!(stale.text().contains("isn't on the latest screen"));

    let filled = client
        .call_tool("fill", json!({"ref": "e4", "text": "qa@example.com"}))
        .await;
    assert!(!filled.is_error());

    client
        .call_tool("finish", json!({"summary": "Signed in."}))
        .await;
    assert_eq!(
        tools.take_turn_end(),
        Some(TurnEnd::Finished {
            summary: "Signed in.".into(),
            assertions: vec![],
        })
    );
    server.stop().await;
}
