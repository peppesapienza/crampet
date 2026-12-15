//! `mark_step`, `ask_user` and `finish` (#25): what they record, and how the host learns the way
//! a turn ended (`TurnToolsTests`).

mod support;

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
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![home()])));
    let screen = traced.screen().await;
    let greeting = ref_of(&screen, "home.greeting");
    let settings = ref_of(&screen, "Settings");

    let output = traced
        .call(
            "finish",
            &format!(
                r#"{{"summary":"Signed in.","assertions":[{{"intent":"Home greets the user","ref":"{greeting}","check":"text","text":"Hello, Ada"}},{{"intent":"Settings is there","ref":"{settings}","check":"visible"}}]}}"#
            ),
        )
        .await;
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

#[tokio::test(flavor = "multi_thread")]
async fn refuses_assertions_it_cant_resolve_so_the_agent_can_finish_again() {
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![home()])));
    let greeting = ref_of(&traced.screen().await, "home.greeting");

    for (assertion, error) in [
        (
            r#"{"intent":"Gone","ref":"e99","check":"visible"}"#.to_owned(),
            "e99 isn't on the latest screen",
        ),
        (
            format!(r#"{{"intent":"Greets","ref":"{greeting}","check":"text"}}"#),
            "has no `text`",
        ),
    ] {
        let output = traced
            .call(
                "finish",
                &format!(r#"{{"summary":"Done.","assertions":[{assertion}]}}"#),
            )
            .await;
        assert!(output.is_error);
        assert!(output.text.contains(error), "{}", output.text);
    }
    assert_eq!(finishes(&traced), Vec::<Finish>::new());
    assert_eq!(traced.tools.take_turn_end(), None);

    traced
        .call(
            "finish",
            &format!(
                r#"{{"summary":"Done.","assertions":[{{"intent":"Greets","ref":"{greeting}","check":"visible"}}]}}"#
            ),
        )
        .await;
    let summaries: Vec<String> = finishes(&traced).into_iter().map(|f| f.summary).collect();
    assert_eq!(summaries, ["Done."]);
    assert_eq!(
        traced.tools.take_turn_end(),
        Some(finished("Done.", &["Greets"]))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_an_assertion_on_a_system_surface() {
    let driver = Arc::new(ScriptedDriver::with_system(
        vec![home()],
        vec![Element::new(Role::Button, "Button").label("Allow")],
        0,
    ));
    let traced = TracedTools::new(&driver);
    let allow = ref_of(&traced.screen().await, "Allow");
    let output = traced
        .call(
            "finish",
            &format!(
                r#"{{"summary":"Done.","assertions":[{{"intent":"A","ref":"{allow}","check":"visible"}}]}}"#
            ),
        )
        .await;
    assert!(output.is_error);
    assert!(output.text.contains("system surface"), "{}", output.text);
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
async fn mark_step_records_its_checks_on_the_latest_screen() {
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![home()])));
    let screen = traced.screen().await;
    let greeting = ref_of(&screen, "home.greeting");
    let output = traced
        .call(
            "mark_step",
            &format!(
                r#"{{"intent":"Look at home","assertions":[{{"intent":"Home greets","ref":"{greeting}","check":"text","text":"Hello, Ada"}}]}}"#
            ),
        )
        .await;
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
async fn mark_step_with_a_bad_check_records_nothing_so_it_can_be_called_again() {
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![home()])));
    let greeting = ref_of(&traced.screen().await, "home.greeting");
    for (assertion, error) in [
        (
            r#"{"intent":"Gone","ref":"e99","check":"visible"}"#.to_owned(),
            "e99 isn't on the latest screen",
        ),
        (
            format!(r#"{{"intent":"Greets","ref":"{greeting}","check":"text"}}"#),
            "has no `text`",
        ),
    ] {
        let output = traced
            .call(
                "mark_step",
                &format!(r#"{{"intent":"Look","assertions":[{assertion}]}}"#),
            )
            .await;
        assert!(output.is_error);
        assert!(output.text.contains(error), "{}", output.text);
    }
    assert_eq!(boundaries(&traced), []);
    let output = traced
        .call(
            "mark_step",
            &format!(
                r#"{{"intent":"Look","assertions":[{{"intent":"Greets","ref":"{greeting}","check":"visible"}}]}}"#
            ),
        )
        .await;
    assert!(!output.is_error);
    assert_eq!(boundaries(&traced).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn mark_step_refuses_a_check_on_a_system_surface() {
    let driver = Arc::new(ScriptedDriver::with_system(
        vec![home()],
        vec![Element::new(Role::Button, "Button").label("Allow")],
        0,
    ));
    let traced = TracedTools::new(&driver);
    let allow = ref_of(&traced.screen().await, "Allow");
    let output = traced
        .call(
            "mark_step",
            &format!(
                r#"{{"intent":"Look","assertions":[{{"intent":"A","ref":"{allow}","check":"visible"}}]}}"#
            ),
        )
        .await;
    assert!(output.is_error);
    assert!(output.text.contains("system surface"), "{}", output.text);
    assert_eq!(boundaries(&traced), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn mark_step_redacts_secrets_in_its_checks() {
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
    let output = traced
        .call(
            "mark_step",
            &format!(
                r#"{{"intent":"Type {SIGN_IN_PASSWORD}","assertions":[{{"intent":"Shows {SIGN_IN_PASSWORD}","ref":"{email}","check":"text","text":"{SIGN_IN_PASSWORD}"}}]}}"#
            ),
        )
        .await;
    assert!(!output.is_error, "{}", output.text);
    let json = serde_json::to_string(&traced.recorder.trace()).unwrap();
    assert!(!json.contains(SIGN_IN_PASSWORD), "{json}");
}

#[tokio::test(flavor = "multi_thread")]
async fn ask_user_ends_the_turn_on_its_question() {
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![home()])));
    let output = traced
        .call("ask_user", r#"{"question":"Delete the account?"}"#)
        .await;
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

    // The last of the turn's ends counts.
    traced.call("finish", r#"{"summary":"Stopped."}"#).await;
    traced.call("ask_user", r#"{"question":"Go on?"}"#).await;
    assert_eq!(
        traced.tools.take_turn_end(),
        Some(TurnEnd::Asked {
            question: "Go on?".into()
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_turn_forgets_what_the_last_one_left() {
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

    traced.tools.begin_turn();
    assert_eq!(traced.tools.take_turn_end(), None);
    assert_eq!(
        traced.tools.dangerous_labels().take_refused(),
        Vec::<String>::new()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn turns_end_without_a_recorder_too() {
    let tools = DeviceTools::new(default_session(&Arc::new(NavigationDriver::new(vec![
        home(),
    ]))));
    let all = tools.tools().unwrap();
    assert!(
        all.iter().all(|tool| tool.name != "mark_step"),
        "a step is only marked in a recording"
    );
    let finish = all.into_iter().find(|tool| tool.name == "finish").unwrap();
    finish.call_text(r#"{"summary":"Done."}"#).await.unwrap();
    assert_eq!(tools.take_turn_end(), Some(finished("Done.", &[])));
}

#[tokio::test(flavor = "multi_thread")]
async fn mark_step_records_a_boundary() {
    let traced = TracedTools::new(&Arc::new(NavigationDriver::new(vec![home()])));
    let output = traced
        .call("mark_step", r#"{"intent":"Open the sign-in screen"}"#)
        .await;
    assert!(!output.is_error);
    let entries = traced.recorder.trace().entries().to_vec();
    assert!(
        matches!(entries.as_slice(), [Entry::StepBoundary { intent, .. }] if intent == "Open the sign-in screen"),
        "Not the boundary: {entries:?}"
    );
    assert_eq!(
        traced.tools.take_turn_end(),
        None,
        "a step isn't the turn's end"
    );
}

#[expect(clippy::too_many_lines, reason = "one scenario, start to end")]
/// Spike S5's journey on a fixture-like sign-in screen, through the tools and then synthesis:
/// the trace the tools record is one the `Synthesizer` drafts the expected flow from.
#[tokio::test(flavor = "multi_thread")]
async fn a_recorded_sign_in_synthesizes_into_its_flow() {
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

    let trace = traced.recorder.trace();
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
    let flow = Synthesizer::default()
        .draft(
            &header,
            &plan,
            &trace,
            &HashMap::from([("TEST_USER_EMAIL".into(), "ada@example.com".into())]),
        )
        .unwrap();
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
