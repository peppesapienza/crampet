//! The Planner: what it makes of the model's structured answer. What it sends is in `golden`.

use crate::support;

use std::sync::Arc;

use crampet_agents::claude_code::Subtype;
use crampet_agents::{AgentBackend, PlannerAgent};
use crampet_authoring::Revision;
use crampet_authoring::plan::Question;
use crampet_authoring::{Plan, PlanRequest, Planner};
use crampet_flows::FlowSummary;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use support::{FakeBackend, MakeResult, TempDir, make};

fn flows() -> Vec<FlowSummary> {
    vec![FlowSummary {
        id: FlowId::new("auth.sign-in"),
        name: "Sign in".into(),
        intent: "Sign in with the test user".into(),
        tags: Vec::new(),
        environments: Vec::new(),
        path: "auth/sign-in.flow.yaml".into(),
    }]
}

fn request() -> PlanRequest {
    PlanRequest {
        vars: vec!["TEST_USER_EMAIL".into()],
        secrets: vec!["TEST_USER_PASSWORD".into()],
        ..PlanRequest::new("Sign in and open Settings", flows())
    }
}

async fn planned(backend: FakeBackend, request: PlanRequest) -> Result<Plan, CrampetError> {
    let scratch = TempDir::new("crampet-planner");
    PlannerAgent::new(Arc::new(backend) as Arc<dyn AgentBackend>, scratch.path())
        .plan(request)
        .await
}

fn result(change: impl FnOnce(&mut MakeResult)) -> FakeBackend {
    let mut arguments = MakeResult::default();
    change(&mut arguments);
    FakeBackend::new(make(arguments))
}

#[tokio::test]
async fn turns_the_structured_answer_into_a_plan() {
    // Given an answer naming a flow, a variable and a secret the project declares
    let backend = FakeBackend::answering(
        r#"{"intents":["Open the Settings tab","Check the Settings screen shows"],"reusedFlows":["auth.sign-in"],"vars":["TEST_USER_EMAIL"],"secrets":["TEST_USER_PASSWORD"],"openQuestions":["Which account signs in?"]}"#,
    );

    // When planning
    let plan = planned(backend, request()).await.unwrap();

    // Then the plan carries each part
    let expected = Plan::with(
        vec![
            "Open the Settings tab".into(),
            "Check the Settings screen shows".into(),
        ],
        vec![FlowId::new("auth.sign-in")],
        vec!["TEST_USER_EMAIL".into()],
        vec!["TEST_USER_PASSWORD".into()],
        vec![Question::new("Which account signs in?")],
    )
    .unwrap();
    assert_eq!(plan, expected);
}

#[tokio::test]
async fn a_revision_keeps_the_answers_already_given() {
    let answered = Question::answered("Which account?", "The admin");
    for (name, asked, expected) in [
        (
            "the model leaves it out and asks something new",
            r#"["Which region?"]"#,
            vec![answered.clone(), Question::new("Which region?")],
        ),
        (
            "the model asks it again",
            r#"[" Which account? "]"#,
            vec![answered.clone()],
        ),
    ] {
        // Given a plan with one answered and one open question
        let previous = Plan::with(
            vec!["Open Settings".into()],
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec![answered.clone(), Question::new("Which language?")],
        )
        .unwrap();
        let request = PlanRequest {
            revision: Some(Revision {
                plan: previous,
                feedback: "Go".into(),
            }),
            ..PlanRequest::new("Open Settings", flows())
        };
        let backend = FakeBackend::answering(&format!(
            r#"{{"intents":["Open Settings"],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":{asked}}}"#
        ));

        // When it's revised
        let plan = planned(backend, request).await.unwrap();

        // Then the answer stays, and what wasn't asked again goes
        assert_eq!(plan.open_questions, expected, "{name}");
    }
}

#[tokio::test]
async fn refuses_an_answer_it_cant_use() {
    let answer = |intents: &str, flows: &str, vars: &str, secrets: &str| {
        FakeBackend::answering(&format!(
            r#"{{"intents":{intents},"reusedFlows":{flows},"vars":{vars},"secrets":{secrets},"openQuestions":[]}}"#
        ))
    };
    for (name, backend, mentions) in [
        ("no steps", answer("[]", "[]", "[]", "[]"), ""),
        ("a blank step", answer(r#"["  "]"#, "[]", "[]", "[]"), ""),
        (
            "an unknown flow",
            answer(r#"["Go"]"#, r#"["auth.login"]"#, "[]", "[]"),
            "auth.login",
        ),
        (
            "an unknown secret",
            answer(r#"["Go"]"#, "[]", "[]", r#"["ADMIN_TOKEN"]"#),
            "ADMIN_TOKEN",
        ),
        (
            "a secret asked for as a variable",
            answer(r#"["Go"]"#, "[]", r#"["TEST_USER_PASSWORD"]"#, "[]"),
            "TEST_USER_PASSWORD",
        ),
        (
            "a missing part",
            FakeBackend::answering(r#"{"intents":["Go"]}"#),
            "",
        ),
        ("not JSON", FakeBackend::answering("a plan"), ""),
        (
            "no structured output",
            result(|r| r.text = Some("Here is a plan: …".into())),
            "",
        ),
    ] {
        // When planning on that answer
        let error = planned(backend, request()).await.unwrap_err();

        // Then it's refused
        assert_eq!(error.code, Code::AgentOutputInvalid, "{name}");
        assert!(error.message.contains(mentions), "{name}: {error}");
    }
}

/// The Synthesiser shares this path, so it's checked here only.
#[tokio::test]
async fn a_turn_that_didnt_complete_is_an_error() {
    let capped = |subtype: Subtype| {
        result(|r| {
            r.subtype = subtype;
            r.is_error = true;
        })
    };
    for (name, backend, code, mentions) in [
        (
            "the turn failed",
            result(|r| {
                r.is_error = true;
                r.text = Some("Not logged in · Please run /login".into());
            }),
            Code::AgentBackendUnavailable,
            "Not logged in",
        ),
        (
            "the budget cap",
            capped(Subtype::ERROR_MAX_BUDGET_USD),
            Code::BudgetExceeded,
            "",
        ),
        (
            "the turn cap",
            capped(Subtype::ERROR_MAX_TURNS),
            Code::BudgetExceeded,
            "",
        ),
        (
            "the backend's own error",
            FakeBackend::failing(CrampetError::new(Code::AgentBackendUnavailable, "gone")),
            Code::AgentBackendUnavailable,
            "gone",
        ),
    ] {
        // When planning on that backend
        let error = planned(backend, request()).await.unwrap_err();

        // Then the code says what happened
        assert_eq!(error.code, code, "{name}");
        assert!(error.message.contains(mentions), "{name}: {error}");
    }
}
