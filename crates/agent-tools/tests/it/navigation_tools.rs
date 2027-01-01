//! The navigation tools over MCP, each on a `NavigationDriver` script.

use crate::support;

use std::sync::Arc;
use std::time::Duration;

use crampet_agent_tools::{AgentToolServer, AppRelauncher, DeviceTools, DeviceToolsOptions};
use crampet_device::{ElementNode, ElementRef, Traits};
use crampet_device_test_support::{Element, session, ui_driver};
use crampet_primitives::{Point, Rect, Role};
use serde_json::json;
use support::{Client, FakeRelauncher, NavigationDriver, serve};

fn list() -> Vec<Element> {
    vec![
        Element::new(Role::List, "Table").identifier("items"),
        Element::new(Role::Cell, "Cell").label("Item 1"),
    ]
}

fn done() -> Vec<Element> {
    vec![Element::new(Role::StaticText, "StaticText").label("Done")]
}

/// The tools of a session on `driver`, served, after a first `observe`.
async fn with_tools(
    driver: &Arc<NavigationDriver>,
    relauncher: Option<Arc<dyn AppRelauncher>>,
) -> (Client, AgentToolServer) {
    let tools = DeviceTools::with_options(
        Arc::new(session(ui_driver(driver), Duration::from_millis(300))),
        DeviceToolsOptions {
            relauncher,
            ..DeviceToolsOptions::default()
        },
    );
    let (client, server) = serve(&tools, None).await;
    client.call_tool("observe", json!({})).await;
    (client, server)
}

#[tokio::test(flavor = "multi_thread")]
async fn screenshot_returns_a_jpeg() {
    // Given an observed screen
    let driver = Arc::new(NavigationDriver::new(vec![list()]));
    let (client, server) = with_tools(&driver, None).await;

    // When a screenshot is asked for
    let result = client.call_tool("screenshot", json!({})).await;

    // Then a half-scale JPEG comes back with its size
    assert!(!result.is_error());
    assert!(result.text().contains("200×400"));
    assert_eq!(
        result.images(),
        [("/9j/2Q==".to_owned(), "image/jpeg".to_owned())]
    );
    assert_eq!(
        driver.calls().last().map(String::as_str),
        Some("screenshot 0.5")
    );
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn long_press_acts_by_identity_and_returns_the_settled_screen() {
    // Given a cell with a label
    let driver = Arc::new(NavigationDriver::new(vec![list(), done()]));
    let (client, server) = with_tools(&driver, None).await;

    // When it's long-pressed
    let result = client
        .call_tool("long_press", json!({"ref": "e3", "duration_ms": 700}))
        .await;

    // Then the driver finds it by identity, and the next screen comes back
    assert!(!result.is_error(), "{}", result.text());
    assert!(
        result
            .text()
            .starts_with("Long-pressed e3. The screen changed:")
    );
    assert!(result.text().contains(r#""Done""#));
    assert_eq!(
        driver.calls().first().map(String::as_str),
        Some(r#"longPress(0.7 seconds) type=Cell label="Item 1""#)
    );
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scroll_drags_through_the_scroll_view_and_swipe_through_the_screen() {
    // Given a scroll view in the middle of the screen
    let feed = ElementNode::new(
        ElementRef::new(2),
        Role::ScrollView,
        "ScrollView",
        Rect::new(0.0, 100.0, 400.0, 300.0),
    )
    .with_identifier("feed")
    .with_traits(Traits::ENABLED.union(Traits::SCROLLABLE));
    let moved = ElementNode::new(
        ElementRef::new(2),
        Role::StaticText,
        "StaticText",
        Rect::new(0.0, 0.0, 100.0, 40.0),
    )
    .with_label("Done");
    let driver = Arc::new(NavigationDriver::trees(vec![
        vec![feed.clone()],
        vec![moved.clone()],
        vec![feed],
        vec![moved],
    ]));
    let (client, server) = with_tools(&driver, None).await;

    // When the screen is scrolled down, then swiped down
    let scrolled = client
        .call_tool("scroll", json!({"direction": "down"}))
        .await;
    client.call_tool("observe", json!({})).await;
    let swiped = client
        .call_tool("swipe", json!({"direction": "down"}))
        .await;

    // Then scroll drags inside the view, against the swipe's way, and swipe across the screen
    assert!(
        scrolled
            .text()
            .starts_with("Scrolled down. The screen changed:"),
        "{}",
        scrolled.text()
    );
    assert!(swiped.text().starts_with("Swiped down."));

    let drags = driver.swipes();
    assert_eq!(
        drags[0],
        (Point::new(200.0, 310.0), Point::new(200.0, 190.0))
    );
    assert_eq!(
        drags[1],
        (Point::new(200.0, 240.0), Point::new(200.0, 560.0))
    );
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn swipe_stays_inside_the_named_element() {
    // Given a row
    let row = Element::new(Role::Cell, "Cell")
        .label("Row")
        .frame(Rect::new(0.0, 200.0, 400.0, 80.0));
    let driver = Arc::new(NavigationDriver::new(vec![vec![row], done()]));
    let (client, server) = with_tools(&driver, None).await;

    // When it's swiped left
    let result = client
        .call_tool("swipe", json!({"direction": "left", "ref": "e2"}))
        .await;

    // Then the drag goes leftwards inside it
    assert!(!result.is_error(), "{}", result.text());
    let (start, end) = driver.swipes()[0];
    assert!(end.x < start.x);
    assert!((200.0..=280.0).contains(&start.y) && (start.y - end.y).abs() < f64::EPSILON);
    server.stop().await;
}

fn bar(button: ElementNode) -> ElementNode {
    ElementNode::new(
        ElementRef::new(3),
        Role::NavigationBar,
        "NavigationBar",
        Rect::new(0.0, 50.0, 400.0, 44.0),
    )
    .with_identifier("Detail")
    .with_children(vec![button])
}

#[tokio::test(flavor = "multi_thread")]
async fn back_taps_the_navigation_bars_back_button() {
    // Given a navigation bar with a back button
    let back = ElementNode::new(
        ElementRef::new(4),
        Role::Button,
        "Button",
        Rect::new(8.0, 50.0, 80.0, 44.0),
    )
    .with_identifier("BackButton")
    .with_label("Home")
    .with_traits(Traits::ENABLED.union(Traits::GOES_BACK));
    let home = ElementNode::new(
        ElementRef::new(2),
        Role::StaticText,
        "StaticText",
        Rect::new(0.0, 0.0, 100.0, 40.0),
    )
    .with_label("Home");
    let driver = Arc::new(NavigationDriver::trees(vec![vec![bar(back)], vec![home]]));
    let (client, server) = with_tools(&driver, None).await;

    // When going back
    let result = client.call_tool("back", json!({})).await;

    // Then that button is tapped
    assert!(!result.is_error(), "{}", result.text());
    assert!(result.text().starts_with("Went back. The screen changed:"));
    let first = driver.calls()[0].clone();
    assert!(first.starts_with("tap "));
    assert!(first.contains(r#"identifier="BackButton""#));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_with_no_back_button_is_an_error_on_ios() {
    let cancel = ElementNode::new(
        ElementRef::new(4),
        Role::Button,
        "Button",
        Rect::new(8.0, 50.0, 80.0, 44.0),
    )
    .with_identifier("Cancel")
    .with_label("Cancel");
    for (name, driver) in [
        ("no navigation bar", NavigationDriver::new(vec![list()])),
        (
            "only another button in the bar",
            NavigationDriver::trees(vec![vec![bar(cancel)]]),
        ),
    ] {
        // Given a screen with nothing that goes back
        let driver = Arc::new(driver);
        let (client, server) = with_tools(&driver, None).await;

        // When going back
        let result = client.call_tool("back", json!({})).await;

        // Then it's an error and nothing is tapped
        assert!(result.is_error(), "{name}");
        assert!(result.text().contains("no back button"), "{name}");
        assert!(driver.calls().is_empty(), "{name}");
        server.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn back_presses_the_devices_button_where_there_is_one() {
    // Given an Android-like device with a back button
    let android = Arc::new(NavigationDriver::scripted(
        vec![list(), done()],
        false,
        true,
        false,
    ));
    let (client, server) = with_tools(&android, None).await;

    // When going back
    let result = client.call_tool("back", json!({})).await;

    // Then it's pressed
    assert!(!result.is_error(), "{}", result.text());
    assert_eq!(android.calls(), ["press back"]);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn handle_alert_answers_with_the_action_or_a_button() {
    // Given an alert
    let driver = Arc::new(NavigationDriver::new(vec![list(), done(), list()]));
    let (client, server) = with_tools(&driver, None).await;

    // When it's accepted, then answered by a button's label
    let accepted = client
        .call_tool("handle_alert", json!({"action": "accept"}))
        .await;
    let tapped = client
        .call_tool(
            "handle_alert",
            json!({"action": "tap_button", "label": "Allow"}),
        )
        .await;

    // Then both reach the device
    assert!(
        accepted
            .text()
            .starts_with("Answered the alert (accept). The screen changed:")
    );
    assert!(!tapped.is_error());
    assert_eq!(
        driver.calls(),
        ["alert accept", r#"alert tapButton("Allow")"#]
    );
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn arguments_a_tool_cant_act_on_are_errors_and_reach_nothing() {
    // Given an observed list
    let driver = Arc::new(NavigationDriver::new(vec![list()]));
    let (client, server) = with_tools(&driver, None).await;

    for (tool, arguments, mentions) in [
        ("long_press", json!({"ref": "e3", "duration_ms": 10}), ""),
        ("scroll", json!({"direction": "up", "ref": "e99"}), ""),
        (
            "handle_alert",
            json!({"action": "tap_button"}),
            "needs a `label`",
        ),
        ("wait_for", json!({}), "exactly one of `text` and `ref`"),
        (
            "wait_for",
            json!({"text": "a", "ref": "e2"}),
            "exactly one of `text` and `ref`",
        ),
        ("wait_for", json!({"text": "a", "timeout_ms": 60_000}), ""),
    ] {
        // When the tool is called
        let result = client.call_tool(tool, arguments.clone()).await;

        // Then it's an error
        assert!(result.is_error(), "{tool} {arguments}");
        assert!(
            result.text().contains(mentions),
            "{tool}: {}",
            result.text()
        );
    }
    assert_eq!(driver.calls(), Vec::<String>::new());
    assert_eq!(driver.swipes(), []);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wait_for_returns_when_the_text_appears_and_says_when_it_times_out() {
    // Given text that appears on the third look
    let driver = Arc::new(NavigationDriver::scripted(
        vec![list(), list(), done()],
        true,
        false,
        false,
    ));
    let (client, server) = with_tools(&driver, None).await;

    // When waiting for it, and for text that never comes
    let appeared = client
        .call_tool("wait_for", json!({"text": "Done", "timeout_ms": 5000}))
        .await;
    let missing = client
        .call_tool("wait_for", json!({"text": "Nope", "timeout_ms": 50}))
        .await;

    // Then each says how it ended, neither as an error
    assert!(!appeared.is_error());
    assert!(
        appeared
            .text()
            .starts_with(r#""Done" is visible. The screen is:"#)
    );
    assert!(!missing.is_error());
    assert!(
        missing
            .text()
            .starts_with(r#"Timed out after 50 ms: "Nope" is still not visible."#)
    );
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wait_for_gone_takes_a_text_or_a_ref() {
    for (target, value, says) in [
        ("text", "Item 1", r#""Item 1" is gone."#),
        ("ref", "e3", "e3 is gone."),
    ] {
        // Given a cell that leaves on the third look
        let driver = Arc::new(NavigationDriver::scripted(
            vec![list(), list(), done()],
            true,
            false,
            false,
        ));
        let (client, server) = with_tools(&driver, None).await;

        // When waiting for it to go
        let mut arguments = json!({"state": "gone", "timeout_ms": 5000});
        arguments[target] = value.into();
        let gone = client.call_tool("wait_for", arguments).await;

        // Then it says it went
        assert!(gone.text().starts_with(says), "{target}: {}", gone.text());
        server.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_element_outside_the_screen_is_not_visible() {
    // Given a button below the screen's bottom
    let below = ElementNode::new(
        ElementRef::new(2),
        Role::Button,
        "Button",
        Rect::new(0.0, 900.0, 100.0, 40.0),
    )
    .with_label("Far");
    let driver = Arc::new(NavigationDriver::trees(vec![vec![below]]));
    let (client, server) = with_tools(&driver, None).await;

    for (target, value, named) in [("ref", "e2", "e2"), ("text", "Far", r#""Far""#)] {
        // When waiting for it
        let mut arguments = json!({"timeout_ms": 50});
        arguments[target] = value.into();
        let result = client.call_tool("wait_for", arguments).await;

        // Then it times out
        let expected = format!("Timed out after 50 ms: {named} is still not visible.");
        assert!(result.text().starts_with(&expected), "{}", result.text());
    }
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn relaunch_restarts_the_app_and_returns_its_first_screen() {
    // Given tools with a relauncher
    let relauncher = Arc::new(FakeRelauncher::default());
    let (client, server) = with_tools(
        &Arc::new(NavigationDriver::new(vec![list()])),
        Some(relauncher.clone()),
    )
    .await;

    // When relaunching clean, then as it is
    let clean = client
        .call_tool("relaunch", json!({"clear_state": true}))
        .await;
    client.call_tool("relaunch", json!({})).await;

    // Then the choice reaches the relauncher and the screen comes back
    assert!(!clean.is_error(), "{}", clean.text());
    assert!(
        clean
            .text()
            .starts_with("Relaunched with a clean state. The screen is:")
    );
    assert!(clean.text().contains(r#""Item 1""#));
    assert_eq!(relauncher.requests(), [true, false]);
    server.stop().await;
}
