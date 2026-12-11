//! The `InteractionTrace` the device tools record (#27): each call that acts or waits, its
//! element on the screen before it, and how it ended, redacted (boundary 7)
//! (`TraceRecordingTests`).

mod support;

use std::sync::Arc;
use std::time::Duration;

use crampet_agent_tools::{DangerousLabels, DeviceTools};
use crampet_device::trace::{AlertResponse, Entry, Kind, Outcome, WaitState};
use crampet_device::{ElementNode, ElementRef, ScrollDirection, Traits};
use crampet_device_test_support::Element;
use crampet_primitives::{Rect, Role};
use support::{
    EchoDriver, FakeRelauncher, NavigationDriver, Secrets, TracedOptions, TracedTools, VALUE,
    default_session, ref_of,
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

#[tokio::test(flavor = "multi_thread")]
async fn records_a_tap_on_the_screen_it_started_from() {
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![list(), done()])));
    let before = traced.screen().await;
    let item = ref_of(&before, "Item 1");

    traced.call("tap", &format!(r#"{{"ref":"{item}"}}"#)).await;

    let actions = traced.actions();
    assert_eq!(actions.len(), 1);
    let action = &actions[0];
    assert_eq!(action.kind(), &Kind::Tap);
    assert_eq!(action.outcome(), &Outcome::Changed);
    assert_eq!(action.target().map(|target| &target.screen), Some(&before));
    assert_eq!(
        action
            .target()
            .and_then(|target| target.fingerprint.label.as_deref()),
        Some("Item 1")
    );
    assert_ne!(traced.screen().await, before);
}

#[expect(clippy::too_many_lines, reason = "one scenario, start to end")]
#[tokio::test(flavor = "multi_thread")]
async fn records_every_tool_that_acts_or_waits() {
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

    let actions = traced.actions();
    let tools: Vec<&str> = actions.iter().map(|action| action.kind().tool()).collect();
    assert_eq!(
        tools,
        [
            "tap",
            "long_press",
            "scroll",
            "swipe",
            "back",
            "hide_keyboard",
            "handle_alert",
            "wait_for",
            "wait_for",
            "relaunch",
        ]
    );
    let names: Vec<Option<&str>> = actions
        .iter()
        .map(|action| {
            action.target().and_then(|target| {
                target
                    .fingerprint
                    .label
                    .as_deref()
                    .or(target.fingerprint.identifier.as_deref())
            })
        })
        .collect();
    assert_eq!(
        names,
        [
            Some("Item 1"),
            Some("Item 1"),
            Some("feed"),
            None,
            Some("Home"),
            None,
            None,
            Some("Item 1"),
            None,
            None,
        ]
    );
    assert_eq!(
        actions[2].kind(),
        &Kind::Scroll {
            direction: ScrollDirection::Down
        }
    );
    assert_eq!(
        actions[3].kind(),
        &Kind::Swipe {
            direction: ScrollDirection::Left
        }
    );
    assert_eq!(
        actions[6].kind(),
        &Kind::HandleAlert {
            response: AlertResponse::Tap {
                button: "Allow".into()
            }
        }
    );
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
    assert_eq!(relauncher.requests(), [true]);
}

#[tokio::test(flavor = "multi_thread")]
async fn records_refusals_on_an_element_as_failed_and_stale_refs_not_at_all() {
    let failing = TracedTools::new(&Arc::new(NavigationDriver::scripted(
        vec![list(), list()],
        false,
        false,
        true,
    )));
    let item = ref_of(&failing.screen().await, "Item 1");
    failing.call("tap", &format!(r#"{{"ref":"{item}"}}"#)).await;
    failing.call("tap", r#"{"ref":"e99"}"#).await;
    failing
        .call(
            "long_press",
            &format!(r#"{{"ref":"{item}","duration_ms":1}}"#),
        )
        .await;

    let actions = failing.actions();
    assert_eq!(actions.len(), 1);
    let Outcome::Failed { message } = actions[0].outcome() else {
        panic!("Not a failure: {:?}", actions[0].outcome());
    };
    assert!(message.starts_with("TARGET_NOT_FOUND"), "{message}");
    assert_eq!(
        actions[0]
            .target()
            .and_then(|target| target.fingerprint.label.as_deref()),
        Some("Item 1")
    );

    let dangerous = TracedTools::with(
        &Arc::new(NavigationDriver::new(vec![list()])),
        TracedOptions {
            dangerous_labels: DangerousLabels::new(["Item 1"]),
            ..TracedOptions::default()
        },
    );
    let row = ref_of(&dangerous.screen().await, "Item 1");
    dangerous
        .call("tap", &format!(r#"{{"ref":"{row}"}}"#))
        .await;
    let actions = dangerous.actions();
    assert_eq!(actions.len(), 1);
    let Outcome::Failed { message } = actions[0].outcome() else {
        panic!("Not a failure: {:?}", actions[0].outcome());
    };
    assert!(message.starts_with("CONFIRMATION_REQUIRED"), "{message}");
}

#[tokio::test(flavor = "multi_thread")]
async fn redacts_what_fill_secret_typed_everywhere_in_the_trace() {
    let traced = TracedTools::with(&Arc::new(EchoDriver::default()), secret_options());
    let screen = traced.screen().await;
    let (field, submit) = (
        ref_of(&screen, "signIn.password"),
        ref_of(&screen, "Sign in"),
    );

    traced
        .call(
            "fill_secret",
            &format!(r#"{{"ref":"{field}","name":"PASSWORD"}}"#),
        )
        .await;
    traced
        .call("tap", &format!(r#"{{"ref":"{submit}"}}"#))
        .await;
    traced
        .call("fill", &format!(r#"{{"ref":"{field}","text":"{VALUE}"}}"#))
        .await;

    let actions = traced.actions();
    let tools: Vec<&str> = actions.iter().map(|action| action.kind().tool()).collect();
    assert_eq!(tools, ["fill_secret", "tap", "fill"]);
    assert_eq!(
        actions[0].kind(),
        &Kind::FillSecret {
            name: "PASSWORD".into()
        }
    );
    // The field showed the secret when the tap was picked.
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
    let traced = TracedTools::with(&Arc::new(EchoDriver::failing()), secret_options());
    let field = ref_of(&traced.screen().await, "signIn.password");
    traced
        .call(
            "fill_secret",
            &format!(r#"{{"ref":"{field}","name":"PASSWORD"}}"#),
        )
        .await;

    let actions = traced.actions();
    assert_eq!(actions.len(), 1);
    let Outcome::Failed { message } = actions[0].outcome() else {
        panic!("Not a failure: {:?}", actions[0].outcome());
    };
    assert!(message.contains(r#"No field to type "${secrets.PASSWORD}" into"#));
    assert!(!message.contains(VALUE));
}

#[tokio::test(flavor = "multi_thread")]
async fn restarting_forgets_what_was_recorded() {
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![list(), done()])));
    let item = ref_of(&traced.screen().await, "Item 1");
    traced.call("tap", &format!(r#"{{"ref":"{item}"}}"#)).await;
    traced.recorder.restart();
    traced.recorder.record_user("Tap the second item");

    let entries = traced.recorder.trace().entries().to_vec();
    assert!(
        matches!(entries.as_slice(), [Entry::User { text, .. }] if text == "Tap the second item"),
        "Not just the user's feedback: {entries:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_picture_after_an_action_is_of_the_screen_it_left() {
    let traced = TracedTools::new(&Arc::new(NavigationDriver::trees(vec![detail()])));
    let feed = ref_of(&traced.screen().await, "feed");
    traced
        .call(
            "scroll",
            &format!(r#"{{"ref":"{feed}","direction":"down"}}"#),
        )
        .await;
    let entry = traced.recorder.trace().entries().len() - 1;
    assert!(
        traced
            .tools
            .screenshot_after_entry(0.5, entry)
            .await
            .is_some()
    );
    // Only the latest action's screen is kept. Swift asks for entry - 1, which is -1 here.
    assert!(
        traced
            .tools
            .screenshot_after_entry(0.5, entry + 1)
            .await
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn no_picture_once_another_call_moved_the_device_on() {
    let traced = TracedTools::new(&Arc::new(NavigationDriver::trees(vec![detail()])));
    let feed = ref_of(&traced.screen().await, "feed");
    traced
        .call(
            "scroll",
            &format!(r#"{{"ref":"{feed}","direction":"down"}}"#),
        )
        .await;
    let entry = traced.recorder.trace().entries().len() - 1;
    // The next call reaches the device before the picture is taken.
    traced.call("observe", "").await;
    assert!(
        traced
            .tools
            .screenshot_after_entry(0.5, entry)
            .await
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn no_picture_while_a_secret_is_on_screen() {
    let traced = TracedTools::with(&Arc::new(EchoDriver::default()), secret_options());
    let field = ref_of(&traced.screen().await, "signIn.password");
    traced
        .call(
            "fill_secret",
            &format!(r#"{{"ref":"{field}","name":"PASSWORD"}}"#),
        )
        .await;
    let entry = traced.recorder.trace().entries().len() - 1;
    assert!(
        traced
            .tools
            .screenshot_after_entry(0.5, entry)
            .await
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn records_nothing_without_a_recorder() {
    let tools = DeviceTools::new(default_session(&Arc::new(NavigationDriver::new(vec![
        list(),
        done(),
    ]))));
    let names: Vec<String> = tools
        .tools()
        .unwrap()
        .into_iter()
        .map(|tool| tool.name)
        .collect();
    assert!(!names.contains(&"mark_step".to_owned()));
    assert!(tools.recorder().is_none());
}
