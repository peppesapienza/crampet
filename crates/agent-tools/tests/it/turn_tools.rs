//! `mark_step`, `ask_user` and `finish` (#25): what they record, and how the host learns the way
//! a turn ended.

use crate::support;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crampet_agent_tools::{DangerousLabels, DeviceTools, TurnEnd};
use crampet_authoring::Plan;
use crampet_authoring::synthesizer::{Header, Synthesizer};
use crampet_device::trace::{Check, Entry, Finish, ProposedAssertion};
use crampet_device::{
    ActionOutcome, ElementAction, ElementNode, ElementRef, ElementTarget, Method, Snapshot,
};
use crampet_device_test_support::{Element, ScreenOnlyDriver, ScriptedDriver, app};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Rect, Role};
use crampet_projects::SecretProvider;
use support::{NavigationDriver, TracedOptions, TracedTools, default_session, lock, ref_of};

fn home() -> Vec<Element> {
    vec![
        Element::new(Role::StaticText, "StaticText")
            .identifier("home.greeting")
            .label("Hello, Ada"),
        Element::new(Role::Button, "Button").label("Settings"),
    ]
}

fn finishes(traced: &TracedTools) -> Vec<Finish> {
    traced
        .recorder
        .trace()
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::Finish(finish) => Some(finish.clone()),
            _ => None,
        })
        .collect()
}

fn finished(summary: &str, assertions: &[&str]) -> TurnEnd {
    TurnEnd::Finished {
        summary: summary.into(),
        assertions: assertions.iter().map(|&intent| intent.into()).collect(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn finish_resolves_its_assertions_on_the_latest_screen() {
    // Given an observed Home screen
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![home()])));
    let screen = traced.screen().await;
    let greeting = ref_of(&screen, "home.greeting");
    let settings = ref_of(&screen, "Settings");

    // When the agent finishes with two checks
    let output = traced
        .call(
            "finish",
            &format!(
                r#"{{"summary":"Signed in.","assertions":[{{"intent":"Home greets the user","ref":"{greeting}","check":"text","text":"Hello, Ada"}},{{"intent":"Settings is there","ref":"{settings}","check":"visible"}}]}}"#
            ),
        )
        .await;

    // Then they're recorded on that screen, and the turn has ended
    assert!(!output.is_error, "{}", output.text);
    let finishes = finishes(&traced);
    assert_eq!(finishes.len(), 1);
    let finish = &finishes[0];
    assert_eq!(finish.summary, "Signed in.");
    let intents: Vec<&str> = finish
        .assertions
        .iter()
        .map(|a| a.intent.as_str())
        .collect();
    assert_eq!(intents, ["Home greets the user", "Settings is there"]);
    let checks: Vec<&Check> = finish.assertions.iter().map(|a| &a.check).collect();
    assert_eq!(
        checks,
        [
            &Check::Text {
                equals: "Hello, Ada".into()
            },
            &Check::Visible
        ]
    );
    assert_eq!(
        finish.assertions[0]
            .target
            .fingerprint
            .identifier
            .as_deref(),
        Some("home.greeting")
    );
    assert!(finish.assertions.iter().all(|a| a.target.screen == screen));
    assert_eq!(
        traced.tools.take_turn_end(),
        Some(finished(
            "Signed in.",
            &["Home greets the user", "Settings is there"]
        ))
    );
    assert_eq!(
        traced.tools.take_turn_end(),
        None,
        "the next turn starts with none"
    );
}

fn boundaries(traced: &TracedTools) -> Vec<(String, Vec<ProposedAssertion>)> {
    traced
        .recorder
        .trace()
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::StepBoundary {
                intent, assertions, ..
            } => Some((intent.clone(), assertions.clone())),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn mark_step_records_a_boundary_and_its_checks() {
    // Given an observed Home screen
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![home()])));
    let screen = traced.screen().await;
    let greeting = ref_of(&screen, "home.greeting");

    // When a step is marked with a check
    let output = traced
        .call(
            "mark_step",
            &format!(
                r#"{{"intent":"Look at home","assertions":[{{"intent":"Home greets","ref":"{greeting}","check":"text","text":"Hello, Ada"}}]}}"#
            ),
        )
        .await;

    // Then both are recorded, and the turn goes on
    assert!(!output.is_error, "{}", output.text);
    let marked = boundaries(&traced);
    assert_eq!(marked.len(), 1);
    assert_eq!(marked[0].0, "Look at home");
    assert_eq!(marked[0].1.len(), 1);
    assert_eq!(marked[0].1[0].intent, "Home greets");
    assert_eq!(
        marked[0].1[0].check,
        Check::Text {
            equals: "Hello, Ada".into()
        }
    );
    assert_eq!(marked[0].1[0].target.screen, screen);
    assert_eq!(traced.tools.take_turn_end(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_that_cant_be_resolved_records_nothing_so_the_call_can_be_repeated() {
    for (tool, arguments) in [
        ("finish", r#""summary":"Done.""#),
        ("mark_step", r#""intent":"Look""#),
    ] {
        // Given a Home screen with a system alert over it
        let driver = Arc::new(ScriptedDriver::with_system(
            vec![home()],
            vec![Element::new(Role::Button, "Button").label("Allow")],
            0,
        ));
        let traced = TracedTools::new(&driver);
        let screen = traced.screen().await;
        let greeting = ref_of(&screen, "home.greeting");
        let allow = ref_of(&screen, "Allow");
        let call = |target: &str, check: &str| {
            format!(
                r#"{{{arguments},"assertions":[{{"intent":"A","ref":"{target}","check":"{check}"}}]}}"#
            )
        };

        for (target, check, error) in [
            ("e99", "visible", "e99 isn't on the latest screen"),
            (greeting.as_str(), "text", "has no `text`"),
            (allow.as_str(), "visible", "system surface"),
        ] {
            // When the check can't be resolved
            let output = traced.call(tool, &call(target, check)).await;

            // Then the agent reads why
            assert!(output.is_error, "{tool}: {error}");
            assert!(output.text.contains(error), "{tool}: {}", output.text);
        }
        assert!(traced.recorder.trace().entries().is_empty(), "{tool}");
        assert_eq!(traced.tools.take_turn_end(), None, "{tool}");

        // When it's called again with a good one
        let output = traced.call(tool, &call(&greeting, "visible")).await;

        // Then it's recorded once
        assert!(!output.is_error, "{tool}: {}", output.text);
        assert_eq!(traced.recorder.trace().entries().len(), 1, "{tool}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mark_step_redacts_secrets_in_its_checks() {
    // Given a secret filled into a field that shows it
    let traced = TracedTools::with(
        &Arc::new(SignInDriver::default()),
        TracedOptions {
            secrets: Some(Arc::new(SignInSecrets)),
            ..TracedOptions::default()
        },
    );
    let sign_in = traced.screen().await;
    let password = ref_of(&sign_in, "signIn.password");
    traced
        .call(
            "fill_secret",
            &format!(r#"{{"ref":"{password}","name":"TEST_USER_PASSWORD"}}"#),
        )
        .await;
    let email = ref_of(&traced.screen().await, "signIn.email");

    // When a step is marked quoting the value
    let output = traced
        .call(
            "mark_step",
            &format!(
                r#"{{"intent":"Type {SIGN_IN_PASSWORD}","assertions":[{{"intent":"Shows {SIGN_IN_PASSWORD}","ref":"{email}","check":"text","text":"{SIGN_IN_PASSWORD}"}}]}}"#
            ),
        )
        .await;

    // Then the trace doesn't hold it
    assert!(!output.is_error, "{}", output.text);
    let json = serde_json::to_string(&traced.recorder.trace()).unwrap();
    assert!(!json.contains(SIGN_IN_PASSWORD), "{json}");
}

#[tokio::test(flavor = "multi_thread")]
async fn ask_user_ends_the_turn_on_its_question() {
    // Given a recording session
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![home()])));

    // When the agent asks
    let output = traced
        .call("ask_user", r#"{"question":"Delete the account?"}"#)
        .await;

    // Then the turn ends on the question, once, and it's noted
    assert_eq!(output.text, "Asked. End your turn now.");
    assert_eq!(
        traced.tools.take_turn_end(),
        Some(TurnEnd::Asked {
            question: "Delete the account?".into()
        })
    );
    assert_eq!(traced.tools.take_turn_end(), None);
    let entries = traced.recorder.trace().entries().to_vec();
    assert!(
        matches!(entries.as_slice(), [Entry::Note { text, .. }] if text == "Delete the account?"),
        "Not the question: {entries:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_of_a_turns_ends_counts() {
    // Given a turn that finished
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![home()])));
    traced.call("finish", r#"{"summary":"Stopped."}"#).await;

    // When it then asks
    traced.call("ask_user", r#"{"question":"Go on?"}"#).await;

    // Then the question is the end
    assert_eq!(
        traced.tools.take_turn_end(),
        Some(TurnEnd::Asked {
            question: "Go on?".into()
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_turn_forgets_what_the_last_one_left() {
    // Given a turn that was refused a dangerous tap and asked about it
    let traced = TracedTools::with(
        &Arc::new(NavigationDriver::new(vec![home()])),
        TracedOptions {
            dangerous_labels: DangerousLabels::new(["Settings"]),
            ..TracedOptions::default()
        },
    );
    let settings = ref_of(&traced.screen().await, "Settings");
    let refused = traced
        .call("tap", &format!(r#"{{"ref":"{settings}"}}"#))
        .await;
    assert!(refused.text.contains("CONFIRMATION_REQUIRED"));
    traced
        .call("ask_user", r#"{"question":"Delete the account?"}"#)
        .await;

    // When the next turn begins
    traced.tools.begin_turn();

    // Then neither is left
    assert_eq!(traced.tools.take_turn_end(), None);
    assert_eq!(
        traced.tools.dangerous_labels().take_refused(),
        Vec::<String>::new()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn turns_end_without_a_recorder_too() {
    // Given tools that record nothing, so offer no `mark_step`
    let tools = DeviceTools::new(default_session(&Arc::new(NavigationDriver::new(vec![
        home(),
    ]))));
    let all = tools.tools().unwrap();
    assert!(all.iter().all(|tool| tool.name != "mark_step"));
    let finish = all.into_iter().find(|tool| tool.name == "finish").unwrap();

    // When the agent finishes
    finish.call_text(r#"{"summary":"Done."}"#).await.unwrap();

    // Then the turn has ended
    assert_eq!(tools.take_turn_end(), Some(finished("Done.", &[])));
}

/// Spike S5's journey on a fixture-like sign-in screen, through the tools.
async fn signed_in() -> TracedTools {
    let traced = TracedTools::with(
        &Arc::new(SignInDriver::default()),
        TracedOptions {
            secrets: Some(Arc::new(SignInSecrets)),
            ..TracedOptions::default()
        },
    );
    let sign_in = traced.screen().await;
    let (email, password) = (
        ref_of(&sign_in, "signIn.email"),
        ref_of(&sign_in, "signIn.password"),
    );

    traced
        .call(
            "fill",
            &format!(r#"{{"ref":"{email}","text":"ada@example.com"}}"#),
        )
        .await;
    traced
        .call(
            "fill_secret",
            &format!(r#"{{"ref":"{password}","name":"TEST_USER_PASSWORD"}}"#),
        )
        .await;
    traced
        .call(
            "mark_step",
            r#"{"intent":"Enter the test user's credentials"}"#,
        )
        .await;
    traced
        .call(
            "tap",
            &format!(r#"{{"ref":"{}"}}"#, ref_of(&sign_in, "Continue")),
        )
        .await;
    traced
        .call("mark_step", r#"{"intent":"Submit the sign-in form"}"#)
        .await;
    let greeting = ref_of(&traced.screen().await, "home.greeting");
    traced
        .call(
            "finish",
            &format!(
                r#"{{"summary":"Signed in; Home greets Ada.","assertions":[{{"intent":"Home greets the signed-in user","ref":"{greeting}","check":"visible"}}]}}"#
            ),
        )
        .await;
    traced
}

/// The trace the tools record is one the `Synthesizer` drafts the expected flow from.
#[tokio::test(flavor = "multi_thread")]
async fn a_recorded_sign_in_synthesizes_into_its_flow() {
    // Given a recorded sign-in and its plan
    let trace = signed_in().await.recorder.trace();
    let json = serde_json::to_string(&trace).unwrap();
    assert!(!json.contains(SIGN_IN_PASSWORD));

    let plan = Plan::with(
        vec![
            "Enter the test user's credentials".into(),
            "Submit the sign-in form".into(),
        ],
        vec![],
        vec!["TEST_USER_EMAIL".into()],
        vec!["TEST_USER_PASSWORD".into()],
        vec![],
    )
    .unwrap();
    let header = Header {
        id: FlowId::new("auth.sign-in"),
        name: "Sign in".into(),
        intent: "Sign in with the test user".into(),
        launch: None,
    };

    // When the flow is drafted
    let flow = Synthesizer::default()
        .draft(
            &header,
            &plan,
            &trace,
            &HashMap::from([("TEST_USER_EMAIL".into(), "ada@example.com".into())]),
        )
        .unwrap();

    // Then it's the expected one, with no secret in it
    let yaml = flow.yaml();
    let steps = &yaml[yaml.find("steps:\n").unwrap()..];
    assert_eq!(
        steps,
        r#"steps:
  - id: s1
    intent: "Enter the test user's credentials: type into “Email”"
    inputText:
      selector: { id: "signIn.email" }
      fallbacks: [{ role: textField, label: "Email" }]
      text: "${vars.TEST_USER_EMAIL}"
  - id: s2
    intent: "Enter the test user's credentials: type into “Password”"
    inputText:
      selector: { id: "signIn.password" }
      fallbacks: [{ role: secureTextField, label: "Password" }]
      text: "${secrets.TEST_USER_PASSWORD}"
  - id: s3
    intent: Submit the sign-in form
    tapOn:
      selector: { role: button, label: "Continue" }
  - id: s4
    intent: Home greets the signed-in user
    assertVisible:
      selector: { id: "home.greeting" }
"#
    );
}

const SIGN_IN_PASSWORD: &str = "s3cret-Ada!";

#[derive(Debug)]
struct SignInSecrets;

#[async_trait]
impl SecretProvider for SignInSecrets {
    async fn secret(&self, name: &str) -> Result<String, CrampetError> {
        if name != "TEST_USER_PASSWORD" {
            return Err(CrampetError::new(
                Code::SecretNotFound,
                format!("No secret {name}"),
            ));
        }
        Ok(SIGN_IN_PASSWORD.into())
    }
}

/// The fixture's sign-in screen, whose fields show what was typed (an unmasked one does), then
/// Home once Continue is tapped.
#[derive(Debug, Default)]
struct SignInDriver {
    state: Mutex<(HashMap<String, String>, bool)>,
}

#[async_trait]
impl ScreenOnlyDriver for SignInDriver {
    async fn snapshot(
        &self,
        _app_id: &str,
        generation: u64,
        _including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        let (typed, signed_in) = lock(&self.state).clone();
        let field = |r#ref, role, id: &str, label: &str, y| {
            let native = if role == Role::TextField {
                "TextField"
            } else {
                "SecureTextField"
            };
            let mut node = ElementNode::new(
                ElementRef::new(r#ref),
                role,
                native,
                Rect::new(20.0, y, 360.0, 44.0),
            )
            .with_identifier(id)
            .with_label(label);
            node.value = typed.get(id).cloned();
            node
        };
        let children = if signed_in {
            vec![
                ElementNode::new(
                    ElementRef::new(2),
                    Role::StaticText,
                    "StaticText",
                    Rect::new(20.0, 100.0, 360.0, 30.0),
                )
                .with_identifier("home.greeting")
                .with_text("Hello, Ada"),
            ]
        } else {
            vec![
                field(2, Role::TextField, "signIn.email", "Email", 100.0),
                field(
                    3,
                    Role::SecureTextField,
                    "signIn.password",
                    "Password",
                    160.0,
                ),
                ElementNode::new(
                    ElementRef::new(4),
                    Role::Button,
                    "Button",
                    Rect::new(20.0, 220.0, 360.0, 44.0),
                )
                .with_label("Continue"),
            ]
        };
        Ok(app(children, Vec::new(), generation))
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        let ElementTarget::Element {
            query,
            expected_frame,
        } = target
        else {
            return Err(CrampetError::new(Code::Internal, "Only element targets"));
        };
        let mut state = lock(&self.state);
        if let ElementAction::TypeText { text, .. } = action {
            state.0.insert(
                query.identifier_value().unwrap_or_default().to_owned(),
                text.clone(),
            );
        } else {
            state.1 = state.1 || query.label_value() == Some("Continue");
        }
        Ok(ActionOutcome {
            method: Method::Element,
            resolved_frame: *expected_frame,
            matches: 1,
        })
    }
}
