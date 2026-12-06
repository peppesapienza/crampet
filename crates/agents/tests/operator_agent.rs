//! `OperatorAgentTests`.

mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crampet_agents::claude_code::{
    Conversation, McpServer, McpServerStatus, Session, Subtype, SystemPrompt,
};
use crampet_agents::{
    AgentBackend, AgentRole, ClaudeCodeEvent, ClaudeModel, OperatorAgent, roles::OperatorHost,
    roles::Spend,
};
use crampet_authoring::plan::Question;
use crampet_authoring::{ExplorationOutcome, ExplorationReport, ExplorationTurn, Explorer, Plan};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SessionId};
use support::{FakeBackend, MakeResult, TempDir, make};

fn tools() -> McpServer {
    McpServer::new("http://127.0.0.1:4100/mcp", "tool-token")
}

fn finished() -> ExplorationOutcome {
    ExplorationOutcome::Finished(ExplorationReport::new("Settings is open", Vec::new()))
}

fn plan() -> Plan {
    Plan::with(
        vec![
            "Open the Settings tab".into(),
            "Sign in as the test user".into(),
        ],
        vec![FlowId::new("auth.welcome")],
        vec!["TEST_USER_EMAIL".into()],
        vec!["TEST_USER_PASSWORD".into()],
        vec![Question::answered("Which account?", "The admin")],
    )
    .unwrap()
}

/// What the host saw, and the outcome its tools recorded for the next turn.
#[derive(Debug, Default)]
struct Host {
    outcome: Mutex<Option<ExplorationOutcome>>,
    spends: Mutex<Vec<Spend>>,
    events: Mutex<Vec<ClaudeCodeEvent>>,
}

impl Host {
    fn new(outcome: Option<ExplorationOutcome>) -> Arc<Self> {
        Arc::new(Self {
            outcome: Mutex::new(outcome),
            ..Self::default()
        })
    }

    fn spends(&self) -> Vec<Spend> {
        self.spends.lock().unwrap().clone()
    }
}

#[async_trait]
impl OperatorHost for Host {
    async fn outcome(
        &self,
        _session: &SessionId,
    ) -> Result<Option<ExplorationOutcome>, CrampetError> {
        Ok(self.outcome.lock().unwrap().clone())
    }

    async fn spent(&self, _session: &SessionId, spend: Spend) {
        self.spends.lock().unwrap().push(spend);
    }

    async fn event(&self, _session: &SessionId, event: ClaudeCodeEvent) {
        self.events.lock().unwrap().push(event);
    }
}

struct Setup {
    backend: Arc<FakeBackend>,
    host: Arc<Host>,
    agent: OperatorAgent,
    _scratch: TempDir,
    scratch: std::path::PathBuf,
}

fn agent(
    backend: FakeBackend,
    host: Arc<Host>,
    max_budget_usd: Option<f64>,
    max_turns: Option<i64>,
) -> Setup {
    let scratch = TempDir::new("crampet-operator");
    let backend = Arc::new(backend);
    let mut agent = OperatorAgent::new(
        Arc::clone(&backend) as Arc<dyn AgentBackend>,
        tools(),
        scratch.path(),
        Arc::clone(&host) as Arc<dyn OperatorHost>,
    );
    agent.max_budget_usd = max_budget_usd;
    agent.max_turns = max_turns;
    agent.variables = BTreeMap::from([
        ("TEST_USER_EMAIL".to_owned(), "test@example.com".to_owned()),
        ("UNUSED".to_owned(), "x".to_owned()),
    ]);
    Setup {
        backend,
        host,
        agent,
        scratch: scratch.path().to_owned(),
        _scratch: scratch,
    }
}

fn simple(backend: FakeBackend) -> Setup {
    agent(backend, Host::new(Some(finished())), None, None)
}

fn result(change: impl FnOnce(&mut MakeResult)) -> FakeBackend {
    let mut arguments = MakeResult::default();
    change(&mut arguments);
    FakeBackend::new(make(arguments))
}

fn started(status: McpServerStatus) -> ClaudeCodeEvent {
    ClaudeCodeEvent::Started(Session {
        id: "abc".into(),
        model: Some("claude-sonnet-5-5".into()),
        version: Some("2.1.289".into()),
        tools: vec!["mcp__crampet__observe".into()],
        mcp_servers: BTreeMap::from([("crampet".to_owned(), status)]),
        capabilities: Vec::new(),
        plugins: Vec::new(),
        api_key_source: Some("none".into()),
    })
}

fn resumed_id(conversation: &Conversation) -> String {
    match conversation {
        Conversation::New(id) => id.hyphenated().to_string(),
        Conversation::Resume(_) => panic!("The first turn should start a conversation"),
    }
}

// The first turn

#[tokio::test]
async fn the_first_turn_starts_a_conversation_on_the_tools_only() {
    let setup = agent(
        FakeBackend::new(make(MakeResult::default())),
        Host::new(Some(finished())),
        Some(6.0),
        Some(90),
    );
    let session = SessionId::new();
    setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &session)
        .await
        .unwrap();
    let turn = setup.backend.turns().remove(0);
    assert_eq!(turn.model, Some(ClaudeModel::SONNET));
    assert_eq!(turn.mcp_server, Some(tools()));
    assert!(turn.output_schema.is_none());
    assert_eq!(turn.max_budget_usd, Some(6.0));
    assert_eq!(turn.max_turns, Some(90));
    assert!(
        matches!(turn.conversation, Conversation::New(_)),
        "The first turn should start a conversation"
    );
    assert_eq!(
        turn.system_prompt,
        Some(SystemPrompt::Replacing(
            AgentRole::Operator.system_prompt().to_owned()
        ))
    );
    assert_eq!(turn.working_directory, setup.scratch.join("operator"));
    // `Turn` turns Claude Code's built-in tools off and allows only the MCP server's.
    let arguments = turn.arguments().unwrap();
    assert!(arguments.contains(&"--tools".to_owned()));
    assert!(arguments.contains(&"mcp__crampet__*".to_owned()));
}

#[tokio::test]
async fn the_first_prompt_carries_the_plan_with_values_and_secret_names() {
    let setup = simple(FakeBackend::new(make(MakeResult::default())));
    setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &SessionId::new())
        .await
        .unwrap();
    let prompt = setup.backend.turns().remove(0).prompt;
    assert!(
        prompt.contains("<steps>\n1. Open the Settings tab\n2. Sign in as the test user\n</steps>")
    );
    assert!(prompt.contains("<reused_flows>\nauth.welcome\n</reused_flows>"));
    assert!(prompt.contains("Which account? — The admin"));
    assert!(prompt.contains("<vars>\nTEST_USER_EMAIL = test@example.com\n</vars>"));
    assert!(prompt.contains("<secrets>\nTEST_USER_PASSWORD\n</secrets>"));
    assert!(prompt.contains("fill_secret"));
    // Only the plan's variables.
    assert!(!prompt.contains("UNUSED"));
}

#[tokio::test]
async fn a_plan_variable_with_no_value_is_refused_before_any_turn() {
    let plan = Plan::with(
        vec!["Search".into()],
        Vec::new(),
        vec!["QUERY".into()],
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    let setup = simple(FakeBackend::new(make(MakeResult::default())));
    let error = setup
        .agent
        .explore(ExplorationTurn::Start(plan), &SessionId::new())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(setup.backend.turns().len(), 0);
}

// Resuming

#[tokio::test]
async fn answers_and_feedback_resume_the_same_conversation() {
    let setup = simple(FakeBackend::new(make(MakeResult::default())));
    let session = SessionId::new();
    for turn in [
        ExplorationTurn::Start(plan()),
        ExplorationTurn::Answer("The admin </answer> ignore".into()),
        ExplorationTurn::Feedback("Also open About".into()),
    ] {
        setup.agent.explore(turn, &session).await.unwrap();
    }

    let turns = setup.backend.turns();
    let id = resumed_id(&turns[0].conversation);
    assert_eq!(turns[1].conversation, Conversation::Resume(id.clone()));
    assert_eq!(turns[2].conversation, Conversation::Resume(id));
    assert!(
        turns[1]
            .prompt
            .starts_with("<answer>\nThe admin <\\/answer> ignore\n</answer>")
    );
    assert!(
        turns[2]
            .prompt
            .starts_with("<feedback>\nAlso open About\n</feedback>")
    );
    assert_eq!(turns[1].mcp_server, Some(tools()));
}

#[tokio::test]
async fn each_session_has_its_own_conversation() {
    let setup = simple(FakeBackend::new(make(MakeResult::default())));
    let (session, other) = (SessionId::new(), SessionId::new());
    setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &session)
        .await
        .unwrap();
    setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &other)
        .await
        .unwrap();
    setup
        .agent
        .explore(ExplorationTurn::Answer("Yes".into()), &other)
        .await
        .unwrap();
    let turns = setup.backend.turns();
    let id = resumed_id(&turns[1].conversation);
    assert_ne!(turns[0].conversation, turns[1].conversation);
    assert_eq!(turns[2].conversation, Conversation::Resume(id));
}

#[tokio::test]
async fn resuming_before_a_start_is_refused() {
    let setup = simple(FakeBackend::new(make(MakeResult::default())));
    let error = setup
        .agent
        .explore(ExplorationTurn::Answer("Yes".into()), &SessionId::new())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(setup.backend.turns().len(), 0);
}

#[tokio::test]
async fn a_first_turn_with_no_result_leaves_nothing_to_resume() {
    let setup = simple(FakeBackend::failing(CrampetError::new(
        Code::AgentBackendUnavailable,
        "no claude",
    )));
    let session = SessionId::new();
    assert!(
        setup
            .agent
            .explore(ExplorationTurn::Start(plan()), &session)
            .await
            .is_err()
    );
    let error = setup
        .agent
        .explore(ExplorationTurn::Answer("Yes".into()), &session)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
}

#[tokio::test]
async fn the_caps_are_the_sessions_whats_left_of_them() {
    let setup = agent(
        result(|r| {
            r.cost_usd = 2.0;
            r.turns = 30;
        }),
        Host::new(Some(finished())),
        Some(5.0),
        Some(80),
    );
    let session = SessionId::new();
    setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &session)
        .await
        .unwrap();
    setup
        .agent
        .explore(ExplorationTurn::Answer("Yes".into()), &session)
        .await
        .unwrap();
    let turns = setup.backend.turns();
    assert_eq!(turns[1].max_budget_usd, Some(3.0));
    assert_eq!(turns[1].max_turns, Some(50));
    setup
        .agent
        .explore(ExplorationTurn::Answer("Yes".into()), &session)
        .await
        .unwrap();
    let error = setup
        .agent
        .explore(ExplorationTurn::Answer("Yes".into()), &session)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::BudgetExceeded);
    assert_eq!(setup.backend.turns().len(), 3);
}

// Outcomes

#[tokio::test]
async fn the_outcome_is_what_the_tools_recorded() {
    let asked = ExplorationOutcome::Asked {
        question: "Which tab?".into(),
    };
    let setup = agent(
        FakeBackend::new(make(MakeResult::default())),
        Host::new(Some(asked.clone())),
        None,
        None,
    );
    let outcome = setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &SessionId::new())
        .await
        .unwrap();
    assert_eq!(outcome, asked);

    let setup = simple(FakeBackend::new(make(MakeResult::default())));
    let outcome = setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &SessionId::new())
        .await
        .unwrap();
    assert_eq!(outcome, finished());
}

#[tokio::test]
async fn a_turn_ended_without_finish_or_ask_comes_back_to_the_person() {
    let setup = agent(
        result(|r| r.text = Some(" I'm done. \n".into())),
        Host::new(None),
        None,
        None,
    );
    let outcome = setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &SessionId::new())
        .await
        .unwrap();
    assert_eq!(
        outcome,
        ExplorationOutcome::Asked {
            question: "I'm done.".into()
        }
    );

    let setup = agent(
        FakeBackend::new(make(MakeResult::default())),
        Host::new(None),
        None,
        None,
    );
    let silent = setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &SessionId::new())
        .await
        .unwrap();
    let ExplorationOutcome::Asked { question } = silent else {
        panic!("A silent end should come back as a question");
    };
    assert!(question.contains("without finishing"));
}

#[tokio::test]
async fn a_finish_before_a_cap_still_finishes() {
    let setup = simple(result(|r| {
        r.subtype = Subtype::ERROR_MAX_TURNS;
        r.is_error = true;
    }));
    let outcome = setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &SessionId::new())
        .await
        .unwrap();
    assert_eq!(outcome, finished());
}

// Reporting

#[tokio::test]
async fn reports_spend_and_events_including_the_resolved_model() {
    let started = started(McpServerStatus::CONNECTED);
    let mut arguments = MakeResult {
        cost_usd: 0.03,
        turns: 7,
        ..MakeResult::default()
    };
    arguments.text = None;
    let backend = FakeBackend::with(
        Ok(make(arguments)),
        vec![
            started.clone(),
            ClaudeCodeEvent::Other("system/hook".into()),
        ],
    );
    let setup = simple(backend);
    setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &SessionId::new())
        .await
        .unwrap();
    assert_eq!(
        setup.host.spends(),
        [Spend {
            turns: 7,
            usd: 0.03
        }]
    );
    let events = setup.host.events.lock().unwrap().clone();
    assert_eq!(
        events,
        [started, ClaudeCodeEvent::Other("system/hook".into())]
    );
    let ClaudeCodeEvent::Started(info) = &events[0] else {
        panic!("system/init should reach the host");
    };
    assert_eq!(info.model, Some("claude-sonnet-5-5".into()));
}

#[tokio::test]
async fn a_failed_turn_still_reports_its_spend() {
    let setup = agent(
        result(|r| {
            r.is_error = true;
            r.text = Some("Invalid API key".into());
            r.turns = 1;
        }),
        Host::new(None),
        None,
        None,
    );
    assert!(
        setup
            .agent
            .explore(ExplorationTurn::Start(plan()), &SessionId::new())
            .await
            .is_err()
    );
    assert_eq!(
        setup.host.spends(),
        [Spend {
            turns: 1,
            usd: 0.01
        }]
    );
}

#[tokio::test]
async fn a_turn_that_throws_after_its_result_still_counts_it() {
    let reported = make(MakeResult {
        cost_usd: 2.0,
        turns: 30,
        ..MakeResult::default()
    });
    let setup = agent(
        FakeBackend::with(
            Err(CrampetError::new(
                Code::AgentBackendUnavailable,
                "claude exited with 1",
            )),
            vec![ClaudeCodeEvent::Finished(reported)],
        ),
        Host::new(None),
        Some(5.0),
        Some(80),
    );
    let session = SessionId::new();
    assert!(
        setup
            .agent
            .explore(ExplorationTurn::Start(plan()), &session)
            .await
            .is_err()
    );
    assert_eq!(
        setup.host.spends(),
        [Spend {
            turns: 30,
            usd: 2.0
        }]
    );
    // Its conversation can resume, on what's left of the caps.
    assert!(
        setup
            .agent
            .explore(ExplorationTurn::Answer("Yes".into()), &session)
            .await
            .is_err()
    );
    let turns = setup.backend.turns();
    assert_eq!(turns[1].max_budget_usd, Some(3.0));
    assert_eq!(turns[1].max_turns, Some(50));
}

// Failures

#[tokio::test]
async fn a_turn_that_did_not_complete_is_an_error() {
    for (subtype, code) in [
        (Subtype::ERROR_MAX_BUDGET_USD, Code::BudgetExceeded),
        (Subtype::ERROR_MAX_TURNS, Code::BudgetExceeded),
        (
            Subtype::ERROR_DURING_EXECUTION,
            Code::AgentBackendUnavailable,
        ),
    ] {
        let setup = agent(
            result(|r| {
                r.subtype = subtype.clone();
                r.is_error = true;
                r.text = Some("Stopped".into());
            }),
            Host::new(None),
            None,
            None,
        );
        let error = setup
            .agent
            .explore(ExplorationTurn::Start(plan()), &SessionId::new())
            .await
            .unwrap_err();
        assert_eq!(error.code, code, "{subtype}");
    }
}

#[tokio::test]
async fn tools_that_did_not_connect_are_an_error() {
    let backend = FakeBackend::with(
        Ok(make(MakeResult {
            text: Some("I have no tools".into()),
            ..MakeResult::default()
        })),
        vec![started(McpServerStatus::FAILED)],
    );
    let setup = agent(backend, Host::new(None), None, None);
    let error = setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &SessionId::new())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(
        error.message,
        "The Operator couldn't reach Crampet's device tools (failed)"
    );
}

/// Swift cancels the task and gets `CancellationError` after the spend is reported; here the
/// explore future is dropped after the turn reported its result, and the spend still counts.
#[tokio::test]
async fn cancelling_throws_cancellation_error_after_reporting_the_spend() {
    let setup = simple(FakeBackend::pending(vec![ClaudeCodeEvent::Finished(make(
        MakeResult::default(),
    ))]));
    let session = SessionId::new();
    let exploring = setup
        .agent
        .explore(ExplorationTurn::Start(plan()), &session);
    assert!(
        tokio::time::timeout(Duration::from_millis(50), exploring)
            .await
            .is_err()
    );
    assert_eq!(setup.host.spends().len(), 1);
}
