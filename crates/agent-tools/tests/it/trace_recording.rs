//! The `InteractionTrace` the device tools record (#27): each call that acts or waits, its
//! element on the screen before it, and how it ended, redacted (boundary 7).

use crate::support;

use std::sync::Arc;
use std::time::Duration;

use crampet_agent_tools::DangerousLabels;
use crampet_device::trace::{Action, AlertResponse, Entry, Kind, Outcome, WaitState};
use crampet_device::{ElementNode, ElementRef, ScrollDirection, Traits};
use crampet_device_test_support::Element;
use crampet_primitives::{Rect, Role};
use support::{
    EchoDriver, FakeRelauncher, NavigationDriver, Secrets, TracedOptions, TracedTools, VALUE,
    ref_of,
};

fn list() -> Vec<Element> {
    vec![
        Element::new(Role::List, "Table").identifier("items"),
        Element::new(Role::Cell, "Cell").label("Item 1"),
    ]
}

fn done() -> Vec<Element> {
    vec![Element::new(Role::StaticText, "StaticText").label("Done")]
}

/// A detail screen that stays put: a back button and a feed with one row.
fn detail() -> Vec<ElementNode> {
    vec![
        ElementNode::new(
            ElementRef::new(2),
            Role::NavigationBar,
            "NavigationBar",
            Rect::new(0.0, 50.0, 400.0, 44.0),
        )
        .with_identifier("Detail")
        .with_children(vec![
            ElementNode::new(
                ElementRef::new(3),
                Role::Button,
                "Button",
                Rect::new(8.0, 50.0, 80.0, 44.0),
            )
            .with_identifier("BackButton")
            .with_label("Home")
            .with_traits(Traits::ENABLED.union(Traits::GOES_BACK)),
        ]),
        ElementNode::new(
            ElementRef::new(4),
            Role::ScrollView,
            "ScrollView",
            Rect::new(0.0, 100.0, 400.0, 300.0),
        )
        .with_identifier("feed")
        .with_traits(Traits::ENABLED.union(Traits::SCROLLABLE))
        .with_children(vec![
            ElementNode::new(
                ElementRef::new(5),
                Role::Cell,
                "Cell",
                Rect::new(0.0, 120.0, 400.0, 44.0),
            )
            .with_label("Item 1"),
        ]),
    ]
}

fn secret_options() -> TracedOptions {
    TracedOptions {
        secrets: Some(Arc::new(Secrets)),
        ..TracedOptions::default()
    }
}

/// What names the element `action` was on.
fn target_name(action: &Action) -> Option<&str> {
    let fingerprint = &action.target()?.fingerprint;
    fingerprint
        .label
        .as_deref()
        .or(fingerprint.identifier.as_deref())
}

fn failure_message(action: &Action) -> &str {
    let Outcome::Failed { message } = action.outcome() else {
        panic!("Not a failure: {:?}", action.outcome());
    };
    message
}

/// Calls `fill_secret` with the password on the field of `EchoDriver`'s screen.
async fn fill_password(traced: &TracedTools) {
    let field = ref_of(&traced.screen().await, "signIn.password");
    traced
        .call(
            "fill_secret",
            &format!(r#"{{"ref":"{field}","name":"PASSWORD"}}"#),
        )
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn records_a_tap_on_the_screen_it_started_from() {
    // Given an observed list
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![list(), done()])));
    let before = traced.screen().await;
    let item = ref_of(&before, "Item 1");

    // When a cell is tapped
    traced.call("tap", &format!(r#"{{"ref":"{item}"}}"#)).await;

    // Then the action holds the element on the screen before it
    let actions = traced.actions();
    assert_eq!(actions.len(), 1);
    let action = &actions[0];
    assert_eq!(action.kind(), &Kind::Tap);
    assert_eq!(action.outcome(), &Outcome::Changed);
    assert_eq!(action.target().map(|target| &target.screen), Some(&before));
    assert_eq!(target_name(action), Some("Item 1"));
    assert_ne!(traced.screen().await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn records_every_tool_that_acts_or_waits() {
    // Given a detail screen that stays put, with a relauncher
    let relauncher = Arc::new(FakeRelauncher::default());
    let traced = TracedTools::with(
        &Arc::new(NavigationDriver::trees(vec![detail()])),
        TracedOptions {
            relauncher: Some(relauncher.clone()),
            ..TracedOptions::default()
        },
    );
    let screen = traced.screen().await;
    let (item, feed) = (ref_of(&screen, "Item 1"), ref_of(&screen, "feed"));

    // When every tool is called once, and `wait_for` twice
    for (tool, arguments) in [
        ("observe", String::new()),
        ("screenshot", String::new()),
        ("tap", format!(r#"{{"ref":"{item}"}}"#)),
        ("long_press", format!(r#"{{"ref":"{item}"}}"#)),
        (
            "scroll",
            format!(r#"{{"direction":"down","ref":"{feed}"}}"#),
        ),
        ("swipe", r#"{"direction":"left"}"#.to_owned()),
        ("back", String::new()),
        ("hide_keyboard", String::new()),
        (
            "handle_alert",
            r#"{"action":"tap_button","label":"Allow"}"#.to_owned(),
        ),
        (
            "wait_for",
            r#"{"text":"Item 1","timeout_ms":1000}"#.to_owned(),
        ),
        ("wait_for", r#"{"text":"Nope","timeout_ms":50}"#.to_owned()),
        ("relaunch", r#"{"clear_state":true}"#.to_owned()),
    ] {
        let output = traced.call(tool, &arguments).await;
        assert!(!output.is_error, "{tool}: {}", output.text);
    }

    // Then all but the two that only look are recorded, with their elements
    let actions = traced.actions();
    let recorded: Vec<(&str, Option<&str>)> = actions
        .iter()
        .map(|action| (action.kind().tool(), target_name(action)))
        .collect();
    assert_eq!(
        recorded,
        [
            ("tap", Some("Item 1")),
            ("long_press", Some("Item 1")),
            ("scroll", Some("feed")),
            ("swipe", None),
            ("back", Some("Home")),
            ("hide_keyboard", None),
            ("handle_alert", None),
            ("wait_for", Some("Item 1")),
            ("wait_for", None),
            ("relaunch", None),
        ]
    );
    assert_kinds_and_outcomes(&actions);
    assert_eq!(relauncher.requests(), [true]);
}

/// What each call was given, and how the waits and the relaunch ended.
fn assert_kinds_and_outcomes(actions: &[Action]) {
    let down = ScrollDirection::Down;
    let left = ScrollDirection::Left;
    let allow = AlertResponse::Tap {
        button: "Allow".into(),
    };
    assert_eq!(actions[2].kind(), &Kind::Scroll { direction: down });
    assert_eq!(actions[3].kind(), &Kind::Swipe { direction: left });
    assert_eq!(actions[6].kind(), &Kind::HandleAlert { response: allow });
    assert_eq!(actions[9].kind(), &Kind::Relaunch { clear_state: true });
    assert_eq!(actions[7].outcome(), &Outcome::Unchanged);
    assert_eq!(actions[8].outcome(), &Outcome::TimedOut);
    assert_eq!(actions[9].outcome(), &Outcome::Changed);
    let Kind::WaitFor {
        state: WaitState::Visible,
        text: Some(text),
        waited,
    } = actions[8].kind()
    else {
        panic!("Not the wait for Nope: {:?}", actions[8].kind());
    };
    assert_eq!(text, "Nope");
    assert!(*waited >= Duration::from_millis(50));
}

#[tokio::test(flavor = "multi_thread")]
async fn records_a_refused_action_on_an_element_as_failed() {
    let driver_refuses = TracedTools::new(&Arc::new(NavigationDriver::scripted(
        vec![list(), list()],
        false,
        false,
        true,
    )));
    let needs_confirming = TracedTools::with(
        &Arc::new(NavigationDriver::new(vec![list()])),
        TracedOptions {
            dangerous_labels: DangerousLabels::new(["Item 1"]),
            ..TracedOptions::default()
        },
    );
    for (traced, code) in [
        (driver_refuses, "TARGET_NOT_FOUND"),
        (needs_confirming, "CONFIRMATION_REQUIRED"),
    ] {
        // Given a tap that will be refused
        let item = ref_of(&traced.screen().await, "Item 1");

        // When it's made
        traced.call("tap", &format!(r#"{{"ref":"{item}"}}"#)).await;

        // Then it's recorded with why
        let actions = traced.actions();
        assert_eq!(actions.len(), 1, "{code}");
        assert_eq!(target_name(&actions[0]), Some("Item 1"), "{code}");
        let message = failure_message(&actions[0]);
        assert!(message.starts_with(code), "{message}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn records_nothing_for_a_call_that_never_reached_an_element() {
    // Given an observed list
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![list()])));
    let item = ref_of(&traced.screen().await, "Item 1");

    // When a ref is stale and an argument out of range
    traced.call("tap", r#"{"ref":"e99"}"#).await;
    traced
        .call(
            "long_press",
            &format!(r#"{{"ref":"{item}","duration_ms":1}}"#),
        )
        .await;

    // Then neither is recorded
    assert_eq!(traced.actions(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn redacts_what_fill_secret_typed_everywhere_in_the_trace() {
    // Given a secret filled into a field that shows it
    let traced = TracedTools::with(&Arc::new(EchoDriver::default()), secret_options());
    let screen = traced.screen().await;
    let (field, submit) = (
        ref_of(&screen, "signIn.password"),
        ref_of(&screen, "Sign in"),
    );
    fill_password(&traced).await;

    // When more is done with it on screen, quoting it
    traced
        .call("tap", &format!(r#"{{"ref":"{submit}"}}"#))
        .await;
    traced
        .call("fill", &format!(r#"{{"ref":"{field}","text":"{VALUE}"}}"#))
        .await;

    // Then the screens and the typed text hold the placeholder
    let actions = traced.actions();
    let tools: Vec<&str> = actions.iter().map(|action| action.kind().tool()).collect();
    assert_eq!(tools, ["fill_secret", "tap", "fill"]);
    assert_eq!(
        actions[0].kind(),
        &Kind::FillSecret {
            name: "PASSWORD".into()
        }
    );
    let shown = actions[1].target().and_then(|target| {
        target
            .screen
            .root
            .first(&|node| node.identifier.as_deref() == Some("signIn.password"))
            .cloned()
    });
    assert_eq!(
        shown.and_then(|node| node.label),
        Some("${secrets.PASSWORD}".to_owned())
    );
    assert_eq!(
        actions[2].kind(),
        &Kind::Fill {
            text: "${secrets.PASSWORD}".into()
        }
    );
    let json = serde_json::to_string(&traced.recorder.trace()).unwrap();
    assert!(!json.contains(VALUE));
}

#[tokio::test(flavor = "multi_thread")]
async fn redacts_a_failure_that_quotes_the_secret() {
    // Given a driver whose refusal quotes what it was to type
    let traced = TracedTools::with(&Arc::new(EchoDriver::failing()), secret_options());

    // When the secret is filled
    fill_password(&traced).await;

    // Then the recorded failure quotes the placeholder
    let actions = traced.actions();
    assert_eq!(actions.len(), 1);
    let message = failure_message(&actions[0]);
    assert!(message.contains(r#"No field to type "${secrets.PASSWORD}" into"#));
    assert!(!message.contains(VALUE));
}

#[tokio::test(flavor = "multi_thread")]
async fn restarting_forgets_what_was_recorded() {
    // Given a recorded tap
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![list(), done()])));
    let item = ref_of(&traced.screen().await, "Item 1");
    traced.call("tap", &format!(r#"{{"ref":"{item}"}}"#)).await;

    // When the recording restarts with the user's feedback
    traced.recorder.restart();
    traced.recorder.record_user("Tap the second item");

    // Then only the feedback is there
    let entries = traced.recorder.trace().entries().to_vec();
    assert!(
        matches!(entries.as_slice(), [Entry::User { text, .. }] if text == "Tap the second item"),
        "Not just the user's feedback: {entries:?}"
    );
}

/// Scrolls the detail screen's feed and returns the trace entry it made.
async fn scrolled() -> (TracedTools, usize) {
    let traced = TracedTools::new(&Arc::new(NavigationDriver::trees(vec![detail()])));
    let feed = ref_of(&traced.screen().await, "feed");
    traced
        .call(
            "scroll",
            &format!(r#"{{"ref":"{feed}","direction":"down"}}"#),
        )
        .await;
    let entry = traced.recorder.trace().entries().len() - 1;
    (traced, entry)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_picture_after_an_action_is_of_the_screen_it_left() {
    // Given a recorded scroll
    let (traced, entry) = scrolled().await;

    // When its picture and another entry's are asked for
    let latest = traced.tools.screenshot_after_entry(0.5, entry).await;
    let other = traced.tools.screenshot_after_entry(0.5, entry + 1).await;

    // Then only the latest action has one
    assert!(latest.is_some());
    assert!(other.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn no_picture_once_another_call_moved_the_device_on() {
    // Given a recorded scroll
    let (traced, entry) = scrolled().await;

    // When another call reaches the device before the picture is asked for
    traced.call("observe", "").await;
    let picture = traced.tools.screenshot_after_entry(0.5, entry).await;

    // Then there's none
    assert!(picture.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn no_picture_while_a_secret_is_on_screen() {
    // Given a secret filled into a field that shows it
    let traced = TracedTools::with(&Arc::new(EchoDriver::default()), secret_options());
    fill_password(&traced).await;
    let entry = traced.recorder.trace().entries().len() - 1;

    // When the picture after it is asked for
    let picture = traced.tools.screenshot_after_entry(0.5, entry).await;

    // Then there's none
    assert!(picture.is_none());
}
