//! The navigation tools over MCP, each on a `NavigationDriver` script (`NavigationToolsTests`).

mod support;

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
async fn lists_the_navigation_tools_and_relaunch_only_with_a_relauncher() {
    let (client, server) = with_tools(&Arc::new(NavigationDriver::new(vec![list()])), None).await;
    assert!(!client.tool_names().await.contains(&"relaunch".to_owned()));
    server.stop().await;
    let (client, server) = with_tools(
        &Arc::new(NavigationDriver::new(vec![list()])),
        Some(Arc::new(FakeRelauncher::default())),
    )
    .await;
    assert!(client.tool_names().await.contains(&"relaunch".to_owned()));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn screenshot_returns_a_jpeg() {
    let driver = Arc::new(NavigationDriver::new(vec![list()]));
    let (client, server) = with_tools(&driver, None).await;
    let result = client.call_tool("screenshot", json!({})).await;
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
    let driver = Arc::new(NavigationDriver::new(vec![list(), done()]));
    let (client, server) = with_tools(&driver, None).await;
    let result = client
        .call_tool("long_press", json!({"ref": "e3", "duration_ms": 700}))
        .await;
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

    let too_short = client
        .call_tool("long_press", json!({"ref": "e3", "duration_ms": 10}))
        .await;
    assert!(too_short.is_error());
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scroll_drags_through_the_scroll_view_and_swipe_through_the_screen() {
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
    let scrolled = client
        .call_tool("scroll", json!({"direction": "down"}))
        .await;
    assert!(
        scrolled
            .text()
            .starts_with("Scrolled down. The screen changed:"),
        "{}",
        scrolled.text()
    );
    client.call_tool("observe", json!({})).await;
    let swiped = client
        .call_tool("swipe", json!({"direction": "down"}))
        .await;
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
    let row = Element::new(Role::Cell, "Cell")
        .label("Row")
        .frame(Rect::new(0.0, 200.0, 400.0, 80.0));
    let driver = Arc::new(NavigationDriver::new(vec![vec![row], done()]));
    let (client, server) = with_tools(&driver, None).await;
    let result = client
        .call_tool("swipe", json!({"direction": "left", "ref": "e2"}))
        .await;
    assert!(!result.is_error(), "{}", result.text());
    let (start, end) = driver.swipes()[0];
    assert!(end.x < start.x);
    assert!((200.0..=280.0).contains(&start.y) && (start.y - end.y).abs() < f64::EPSILON);

    let stale = client
        .call_tool("scroll", json!({"direction": "up", "ref": "e99"}))
        .await;
    assert!(stale.is_error());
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
    let result = client.call_tool("back", json!({})).await;
    assert!(!result.is_error(), "{}", result.text());
    assert!(result.text().starts_with("Went back. The screen changed:"));
    let first = driver.calls()[0].clone();
    assert!(first.starts_with("tap "));
    assert!(first.contains(r#"identifier="BackButton""#));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_ignores_the_navigation_bars_other_buttons() {
    let cancel = ElementNode::new(
        ElementRef::new(4),
        Role::Button,
        "Button",
        Rect::new(8.0, 50.0, 80.0, 44.0),
    )
    .with_identifier("Cancel")
    .with_label("Cancel");
    let driver = Arc::new(NavigationDriver::trees(vec![vec![bar(cancel)]]));
    let (client, server) = with_tools(&driver, None).await;
    let result = client.call_tool("back", json!({})).await;
    assert!(result.is_error());
    assert!(driver.calls().is_empty(), "Cancel wasn't tapped");
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn back_without_a_button_is_an_error_on_ios_and_presses_back_on_android() {
    let (client, server) = with_tools(&Arc::new(NavigationDriver::new(vec![list()])), None).await;
    let result = client.call_tool("back", json!({})).await;
    assert!(result.is_error());
    assert!(result.text().contains("no back button"));
    server.stop().await;

    let android = Arc::new(NavigationDriver::scripted(
        vec![list(), done()],
        false,
        true,
        false,
    ));
    let (client, server) = with_tools(&android, None).await;
    let result = client.call_tool("back", json!({})).await;
    assert!(!result.is_error(), "{}", result.text());
    assert_eq!(android.calls(), ["press back"]);
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn handle_alert_answers_with_the_action_or_a_button() {
    let driver = Arc::new(NavigationDriver::new(vec![list(), done(), list()]));
    let (client, server) = with_tools(&driver, None).await;
    let accepted = client
        .call_tool("handle_alert", json!({"action": "accept"}))
        .await;
    assert!(
        accepted
            .text()
            .starts_with("Answered the alert (accept). The screen changed:")
    );

    let tapped = client
        .call_tool(
            "handle_alert",
            json!({"action": "tap_button", "label": "Allow"}),
        )
        .await;
    assert!(!tapped.is_error());
    assert_eq!(
        driver.calls(),
        ["alert accept", r#"alert tapButton("Allow")"#]
    );

    let unlabelled = client
        .call_tool("handle_alert", json!({"action": "tap_button"}))
        .await;
    assert!(unlabelled.is_error());
    assert!(unlabelled.text().contains("needs a `label`"));
    assert_eq!(driver.calls().len(), 2, "nothing reached the device");
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wait_for_returns_when_the_text_appears_and_says_when_it_times_out() {
    let driver = Arc::new(NavigationDriver::scripted(
        vec![list(), list(), done()],
        true,
        false,
        false,
    ));
    let (client, server) = with_tools(&driver, None).await;
    let appeared = client
        .call_tool("wait_for", json!({"text": "Done", "timeout_ms": 5000}))
        .await;
    assert!(!appeared.is_error());
    assert!(
        appeared
            .text()
            .starts_with(r#""Done" is visible. The screen is:"#)
    );

    let missing = client
        .call_tool("wait_for", json!({"text": "Nope", "timeout_ms": 50}))
        .await;
    assert!(!missing.is_error());
    assert!(
        missing
            .text()
            .starts_with(r#"Timed out after 50 ms: "Nope" is still not visible."#)
    );
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wait_for_gone_and_for_a_ref() {
    let driver = Arc::new(NavigationDriver::scripted(
        vec![list(), list(), done()],
        true,
        false,
        false,
    ));
    let (client, server) = with_tools(&driver, None).await;
    let gone = client
        .call_tool(
            "wait_for",
            json!({"text": "Item 1", "state": "gone", "timeout_ms": 5000}),
        )
        .await;
    assert!(gone.text().starts_with(r#""Item 1" is gone."#));
    server.stop().await;

    let ref_driver = Arc::new(NavigationDriver::scripted(
        vec![list(), done()],
        true,
        false,
        false,
    ));
    let (client, server) = with_tools(&ref_driver, None).await;
    let gone = client
        .call_tool(
            "wait_for",
            json!({"ref": "e3", "state": "gone", "timeout_ms": 5000}),
        )
        .await;
    assert!(gone.text().starts_with("e3 is gone."), "{}", gone.text());
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wait_for_a_ref_outside_the_screen_is_not_visible() {
    let below = ElementNode::new(
        ElementRef::new(2),
        Role::Button,
        "Button",
        Rect::new(0.0, 900.0, 100.0, 40.0),
    )
    .with_label("Far");
    let (client, server) =
        with_tools(&Arc::new(NavigationDriver::trees(vec![vec![below]])), None).await;
    let result = client
        .call_tool("wait_for", json!({"ref": "e2", "timeout_ms": 50}))
        .await;
    assert!(
        result
            .text()
            .starts_with("Timed out after 50 ms: e2 is still not visible."),
        "{}",
        result.text()
    );
    let text = client
        .call_tool("wait_for", json!({"text": "Far", "timeout_ms": 50}))
        .await;
    assert!(text.text().starts_with("Timed out after 50 ms"));
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wait_for_needs_exactly_one_of_text_and_ref() {
    let (client, server) = with_tools(&Arc::new(NavigationDriver::new(vec![list()])), None).await;
    for arguments in [json!({}), json!({"text": "a", "ref": "e2"})] {
        let result = client.call_tool("wait_for", arguments).await;
        assert!(result.is_error());
        assert!(result.text().contains("exactly one of `text` and `ref`"));
    }
    let out_of_range = client
        .call_tool("wait_for", json!({"text": "a", "timeout_ms": 60_000}))
        .await;
    assert!(out_of_range.is_error());
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn relaunch_restarts_the_app_and_returns_its_first_screen() {
    let relauncher = Arc::new(FakeRelauncher::default());
    let (client, server) = with_tools(
        &Arc::new(NavigationDriver::new(vec![list()])),
        Some(relauncher.clone()),
    )
    .await;
    let result = client
        .call_tool("relaunch", json!({"clear_state": true}))
        .await;
    assert!(!result.is_error(), "{}", result.text());
    assert!(
        result
            .text()
            .starts_with("Relaunched with a clean state. The screen is:")
    );
    assert!(result.text().contains(r#""Item 1""#));
    client.call_tool("relaunch", json!({})).await;
    assert_eq!(relauncher.requests(), [true, false]);
    server.stop().await;
}
