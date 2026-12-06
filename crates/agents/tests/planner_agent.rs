//! `PlannerAgentTests` and `PlannerAgentCLITests`.

mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use crampet_agents::claude_code::{
    Authentication, ClaudeCodeCli, Configuration, Subtype, SystemPrompt,
};
use crampet_agents::{AgentBackend, AgentRole, ClaudeModel, PlannerAgent};
use crampet_authoring::Revision;
use crampet_authoring::plan::Question;
use crampet_authoring::{Plan, PlanRequest, Planner};
use crampet_flows::FlowSummary;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use support::{FakeBackend, FakeClaude, MakeResult, TempDir, make, stream_lines};

fn flows() -> Vec<FlowSummary> {
    let flow = |id: &str, name: &str, intent: &str, path: &str| FlowSummary {
        id: FlowId::new(id),
        name: name.into(),
        intent: intent.into(),
        tags: Vec::new(),
        environments: Vec::new(),
        path: path.into(),
    };
    vec![
        flow(
            "auth.sign-in",
            "Sign in",
            "Sign in with the test user",
            "auth/sign-in.flow.yaml",
        ),
        flow(
            "home.details-sheet",
            "Open a details sheet",
            "Open an item's sheet",
            "home/details-sheet.flow.yaml",
        ),
    ]
}

fn request() -> PlanRequest {
    PlanRequest {
        vars: vec!["TEST_USER_EMAIL".into()],
        secrets: vec!["TEST_USER_PASSWORD".into()],
        ..PlanRequest::new("Sign in and open Settings", flows())
    }
}

const ANSWER: &str = r#"{"intents":["Open the Settings tab","Check the Settings screen shows"],"reusedFlows":["auth.sign-in"],"vars":[],"secrets":[],"openQuestions":["Which account signs in?"]}"#;

fn planner(backend: &Arc<FakeBackend>, scratch: &TempDir, budget: Option<f64>) -> PlannerAgent {
    let mut planner =
        PlannerAgent::new(Arc::clone(backend) as Arc<dyn AgentBackend>, scratch.path());
    planner.max_budget_usd = budget;
    planner
}

fn plan(
    intents: &[&str],
    reused: &[&str],
    vars: &[&str],
    secrets: &[&str],
    questions: Vec<Question>,
) -> Plan {
    let strings = |items: &[&str]| items.iter().map(|&item| item.to_owned()).collect();
    Plan::with(
        strings(intents),
        reused.iter().map(|&id| FlowId::new(id)).collect(),
        strings(vars),
        strings(secrets),
        questions,
    )
    .unwrap()
}

async fn planned(
    backend: FakeBackend,
    request: PlanRequest,
) -> (Result<Plan, CrampetError>, Arc<FakeBackend>) {
    let scratch = TempDir::new("crampet-planner");
    let backend = Arc::new(backend);
    let result = planner(&backend, &scratch, None).plan(request).await;
    (result, backend)
}

#[tokio::test]
async fn turns_the_structured_answer_into_a_plan() {
    let (plan_made, _) = planned(FakeBackend::answering(ANSWER), request()).await;
    assert_eq!(
        plan_made.unwrap(),
        plan(
            &["Open the Settings tab", "Check the Settings screen shows"],
            &["auth.sign-in"],
            &[],
            &[],
            vec![Question::new("Which account signs in?")]
        )
    );
}

#[tokio::test]
async fn askes_for_a_toolless_structured_turn_on_the_role_model() {
    let scratch = TempDir::new("crampet-planner");
    let backend = Arc::new(FakeBackend::answering(ANSWER));
    planner(&backend, &scratch, Some(0.5))
        .plan(request())
        .await
        .unwrap();
    let turn = backend.turns().remove(0);
    assert_eq!(turn.model, Some(ClaudeModel::SONNET));
    assert!(turn.mcp_server.is_none());
    assert_eq!(turn.max_budget_usd, Some(0.5));
    assert_eq!(
        turn.output_schema.as_deref(),
        AgentRole::Planner.output_schema()
    );
    assert_eq!(
        turn.system_prompt,
        Some(SystemPrompt::Replacing(
            AgentRole::Planner.system_prompt().to_owned()
        )),
        "The system prompt should replace Claude Code's"
    );
    // Always the same directory, so Claude Code's transcripts land in one folder.
    assert_eq!(turn.working_directory, scratch.join("planner"));
}

#[test]
fn the_schema_is_json_and_names_every_part() {
    let schema: serde_json::Value =
        serde_json::from_str(AgentRole::Planner.output_schema().unwrap()).unwrap();
    let mut required: Vec<&str> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part.as_str().unwrap())
        .collect();
    required.sort_unstable();
    assert_eq!(
        required,
        ["intents", "openQuestions", "reusedFlows", "secrets", "vars"]
    );
}

#[tokio::test]
async fn the_request_is_in_the_prompt() {
    let (_, backend) = planned(FakeBackend::answering(ANSWER), request()).await;
    let prompt = backend.turns().remove(0).prompt;
    assert!(prompt.contains("<intent>\nSign in and open Settings\n</intent>"));
    assert!(prompt.contains("auth.sign-in: Sign in — Sign in with the test user"));
    assert!(prompt.contains("TEST_USER_EMAIL"));
    assert!(prompt.contains("TEST_USER_PASSWORD"));
    assert!(!prompt.contains("<feedback>"));
}

#[tokio::test]
async fn a_revision_carries_the_plan_and_the_feedback() {
    let previous = plan(
        &["Open Settings"],
        &["auth.sign-in"],
        &[],
        &["TEST_USER_PASSWORD"],
        vec![Question::answered("Which account?", "The admin")],
    );
    let request = PlanRequest {
        revision: Some(Revision {
            plan: previous,
            feedback: "Also check the version".into(),
        }),
        ..PlanRequest::new("Sign in and open Settings", flows())
    };
    let (_, backend) = planned(FakeBackend::answering(ANSWER), request).await;
    let prompt = backend.turns().remove(0).prompt;
    assert!(prompt.contains("1. Open Settings"));
    assert!(prompt.contains("Reused flows: auth.sign-in"));
    assert!(prompt.contains("Which account? — answered: The admin"));
    assert!(prompt.contains("<feedback>\nAlso check the version\n</feedback>"));
}

fn revising(questions: Vec<Question>) -> PlanRequest {
    PlanRequest {
        revision: Some(Revision {
            plan: plan(&["Open Settings"], &[], &[], &[], questions),
            feedback: "Go".into(),
        }),
        ..PlanRequest::new("Open Settings", flows())
    }
}

#[tokio::test]
async fn a_revision_keeps_the_answers_already_given() {
    // The model leaves "Which account?" out, as asked, and asks something new.
    let backend = FakeBackend::answering(
        r#"{"intents":["Open Settings"],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":["Which region?"]}"#,
    );
    let request = revising(vec![
        Question::answered("Which account?", "The admin"),
        Question::new("Which language?"),
    ]);
    let (plan, _) = planned(backend, request).await;
    assert_eq!(
        plan.unwrap().open_questions,
        [
            Question::answered("Which account?", "The admin"),
            Question::new("Which region?")
        ]
    );
}

#[tokio::test]
async fn a_question_asked_again_stays_answered() {
    let backend = FakeBackend::answering(
        r#"{"intents":["Open Settings"],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":[" Which account? "]}"#,
    );
    let request = revising(vec![Question::answered("Which account?", "The admin")]);
    let plan = planned(backend, request).await.0.unwrap();
    assert_eq!(
        plan.open_questions,
        [Question::answered("Which account?", "The admin")]
    );
    assert_eq!(plan.unanswered_questions().len(), 0);
}

#[tokio::test]
async fn empty_lists_read_as_none() {
    let backend = FakeBackend::answering(
        r#"{"intents":["Go"],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":[]}"#,
    );
    let (_, backend) = planned(backend, PlanRequest::new("Go", Vec::new())).await;
    let prompt = backend.turns().remove(0).prompt;
    for tag in ["flows", "vars", "secrets"] {
        assert!(
            prompt.contains(&format!("<{tag}>\n(none)\n</{tag}>")),
            "{tag}"
        );
    }
}

// Answers it refuses

async fn failure(backend: FakeBackend) -> CrampetError {
    planned(backend, request()).await.0.unwrap_err()
}

async fn refusal(answer: &str) -> CrampetError {
    failure(FakeBackend::answering(answer)).await
}

#[tokio::test]
async fn refuses_a_plan_without_steps() {
    let error =
        refusal(r#"{"intents":[],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":[]}"#)
            .await;
    assert_eq!(error.code, Code::AgentOutputInvalid);
}

#[tokio::test]
async fn refuses_a_blank_step() {
    let error =
        refusal(r#"{"intents":["  "],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":[]}"#)
            .await;
    assert_eq!(error.code, Code::AgentOutputInvalid);
}

#[tokio::test]
async fn refuses_a_flow_the_project_lacks() {
    let error = refusal(
        r#"{"intents":["Go"],"reusedFlows":["auth.login"],"vars":[],"secrets":[],"openQuestions":[]}"#,
    )
    .await;
    assert_eq!(error.code, Code::AgentOutputInvalid);
    assert!(error.message.contains("auth.login"), "{error}");
}

#[tokio::test]
async fn refuses_a_secret_the_project_lacks() {
    let error = refusal(
        r#"{"intents":["Go"],"reusedFlows":[],"vars":[],"secrets":["ADMIN_TOKEN"],"openQuestions":[]}"#,
    )
    .await;
    assert_eq!(error.code, Code::AgentOutputInvalid);
    assert!(error.message.contains("ADMIN_TOKEN"), "{error}");
}

#[tokio::test]
async fn refuses_a_variable_the_project_lacks() {
    // Declared, but as a secret.
    let error = refusal(
        r#"{"intents":["Go"],"reusedFlows":[],"vars":["TEST_USER_PASSWORD"],"secrets":[],"openQuestions":[]}"#,
    )
    .await;
    assert_eq!(error.code, Code::AgentOutputInvalid);
    assert!(error.message.contains("TEST_USER_PASSWORD"), "{error}");
}

#[tokio::test]
async fn accepts_the_names_the_project_declares() {
    let backend = FakeBackend::answering(
        r#"{"intents":["Go"],"reusedFlows":[],"vars":["TEST_USER_EMAIL"],"secrets":["TEST_USER_PASSWORD"],"openQuestions":[]}"#,
    );
    let plan = planned(backend, request()).await.0.unwrap();
    assert_eq!(plan.vars, ["TEST_USER_EMAIL"]);
    assert_eq!(plan.secrets, ["TEST_USER_PASSWORD"]);
}

#[tokio::test]
async fn refuses_an_answer_missing_a_part() {
    let error = refusal(r#"{"intents":["Go"]}"#).await;
    assert_eq!(error.code, Code::AgentOutputInvalid);
}

#[tokio::test]
async fn refuses_an_answer_that_is_not_json() {
    let error = failure(FakeBackend::new(make(MakeResult {
        structured_output: Some(b"a plan".to_vec()),
        ..MakeResult::default()
    })))
    .await;
    assert_eq!(error.code, Code::AgentOutputInvalid);
}

#[tokio::test]
async fn refuses_a_turn_without_structured_output() {
    let error = failure(FakeBackend::new(make(MakeResult {
        text: Some("Here is a plan: …".into()),
        ..MakeResult::default()
    })))
    .await;
    assert_eq!(error.code, Code::AgentOutputInvalid);
    assert_eq!(
        error.hint.as_deref(),
        Some("Try again, or reword the intent")
    );
}

// Failures from below

#[tokio::test]
async fn a_failed_turn_is_backend_unavailable() {
    let error = failure(FakeBackend::new(make(MakeResult {
        is_error: true,
        text: Some("Not logged in · Please run /login".into()),
        ..MakeResult::default()
    })))
    .await;
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert!(error.message.contains("Not logged in"));
}

#[tokio::test]
async fn claude_codes_caps_are_budget_exceeded() {
    for subtype in [Subtype::ERROR_MAX_BUDGET_USD, Subtype::ERROR_MAX_TURNS] {
        let error = failure(FakeBackend::new(make(MakeResult {
            subtype: subtype.clone(),
            is_error: true,
            ..MakeResult::default()
        })))
        .await;
        assert_eq!(error.code, Code::BudgetExceeded, "{subtype}");
    }
}

#[tokio::test]
async fn the_backends_error_passes_through() {
    let error = failure(FakeBackend::failing(CrampetError::new(
        Code::AgentBackendUnavailable,
        "gone",
    )))
    .await;
    assert_eq!(error.message, "gone");
}

// Through Claude Code

/// The Planner on a `ClaudeCodeCli` over a fake `claude`: the arguments it sends and the
/// `structured_output` it reads back.
#[tokio::test]
async fn plans_through_claude_code() {
    let directory = TempDir::new("crampet-planner-cli");
    let result = format!(
        r#"{{"type":"result","subtype":"success","is_error":false,"duration_ms":3000,"num_turns":2,"result":"{{}}","session_id":"abc","total_cost_usd":0.01,"usage":{{"input_tokens":1,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":1}},"permission_denials":[],"terminal_reason":"completed","structured_output":{ANSWER}}}"#
    );
    let claude = FakeClaude::printing(&[stream_lines::INITIALIZED, &result]);
    let cli = ClaudeCodeCli::with_runner(
        Configuration {
            config_directory: Some(directory.join("config")),
            ..Configuration::new(
                "/usr/local/bin/claude",
                Authentication::ApiKey("sk-test".into()),
            )
        },
        claude.clone(),
        BTreeMap::from([("PATH".to_owned(), "/usr/bin".to_owned())]),
    );
    let agent = PlannerAgent::new(Arc::new(cli), directory.join("work"));

    let plan = agent.plan(request()).await.unwrap();

    assert_eq!(plan.reused_flows, [FlowId::new("auth.sign-in")]);
    let arguments = claude.command().unwrap().arguments;
    assert_eq!(arguments[..2], ["--bare", "-p"]);
    for present in ["--json-schema", "--system-prompt", "--tools"] {
        assert!(arguments.contains(&present.to_owned()), "{present}");
    }
    for absent in ["--mcp-config", "--allowedTools"] {
        assert!(!arguments.contains(&absent.to_owned()), "{absent}");
    }
}
