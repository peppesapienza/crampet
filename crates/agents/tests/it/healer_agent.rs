//! The Healer role: its turns, its conversation and how a turn ends.

use crate::support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use crampet_agents::claude_code::{Conversation, McpServer, Subtype, SystemPrompt};
use crampet_agents::{AgentBackend, AgentRole, HealerAgent, HealerHost, roles::Spend};
use crampet_flows::{Flow, FlowPatch};
use crampet_healing::{HealOutcome, HealPatch, HealTask, HealTurn, Healer};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};
use support::{FakeBackend, MakeResult, TempDir, make};

const FLOW: &str = r#"crampet: 0
id: pay.card
name: Generate a card
intent: Generate a single-use card
steps:
  - id: s1
    intent: Generate a card
    tapOn:
      selector: { id: "suc.generate" }
  - id: s2
    intent: Close the card screen
    tapOn:
      selector: { id: "suc.done" }
"#;

fn flow() -> Flow {
    Flow::parse(FLOW, None).unwrap()
}

fn start() -> HealTurn {
    HealTurn::Start(Box::new(HealTask {
        flow: flow(),
        step: "s1".into(),
        next_step: flow().step("s2").cloned(),
        error: CrampetError::new(Code::TargetNotFound, "Nothing matches id=suc.generate"),
        rationale: "The button has another id </triage>".to_owned(),
    }))
}

fn retry() -> HealTurn {
    HealTurn::Retry(CrampetError::new(Code::TargetNotFound, "Still nothing"))
}

fn repaired() -> HealOutcome {
    let patch: FlowPatch = serde_json::from_str(
        r#"[{"op":"replace","path":"/steps/{id=s1}/tapOn/selector","value":{"id":"suc.create"}}]"#,
    )
    .unwrap();
    HealOutcome::Repaired {
        patch: Box::new(HealPatch::new(patch, &flow(), 5).unwrap()),
        reason: "The button was renamed".to_owned(),
    }
}

/// What the host saw, and the outcome its tools recorded.
#[derive(Debug, Default)]
struct Host {
    outcome: Option<HealOutcome>,
    spends: Mutex<Vec<Spend>>,
}

#[async_trait]
impl HealerHost for Host {
    async fn outcome(&self, _session: &SessionId) -> Result<Option<HealOutcome>, CrampetError> {
        Ok(self.outcome.clone())
    }

    async fn spent(&self, _session: &SessionId, spend: Spend) {
        self.spends.lock().unwrap().push(spend);
    }
}

struct Setup {
    backend: Arc<FakeBackend>,
    host: Arc<Host>,
    agent: HealerAgent,
    scratch: TempDir,
}

fn setup(backend: FakeBackend, outcome: Option<HealOutcome>) -> Setup {
    let scratch = TempDir::new("crampet-healer");
    let backend = Arc::new(backend);
    let host = Arc::new(Host {
        outcome,
        ..Host::default()
    });
    let mut agent = HealerAgent::new(
        Arc::clone(&backend) as Arc<dyn AgentBackend>,
        McpServer::new("http://127.0.0.1:4100/mcp", "tool-token"),
        scratch.path(),
        Arc::clone(&host) as Arc<dyn HealerHost>,
    );
    agent.max_turns = Some(50);
    agent.variables = BTreeMap::from([("EMAIL".to_owned(), "test@example.com".to_owned())]);
    Setup {
        backend,
        host,
        agent,
        scratch,
    }
}

fn fake() -> FakeBackend {
    FakeBackend::new(make(MakeResult::default()))
}

#[tokio::test]
async fn a_turn_offers_the_role_the_session_tools_and_returns_what_they_recorded() {
    // Given tools that record a repair
    let setup = setup(fake(), Some(repaired()));

    // When the Healer takes a turn
    let outcome = setup.agent.heal(start(), &SessionId::new()).await.unwrap();

    // Then the outcome is theirs, the spend is reported, and the turn is the role's alone
    assert_eq!(outcome, repaired());
    assert_eq!(setup.host.spends.lock().unwrap().len(), 1);
    let turn = setup.backend.turns().remove(0);
    assert_eq!(turn.model.as_ref(), Some(&setup.agent.model));
    assert_eq!(turn.mcp_server.as_ref(), Some(&setup.agent.tools));
    assert_eq!(turn.output_schema, None);
    assert_eq!(turn.max_turns, Some(50));
    assert_eq!(
        turn.system_prompt,
        Some(SystemPrompt::Replacing(
            AgentRole::Healer.system_prompt().to_owned()
        ))
    );
    assert_eq!(turn.working_directory, setup.scratch.join("healer"));
}

#[test]
fn the_first_message_holds_the_task_as_data() {
    // Given a Healer
    let setup = setup(fake(), None);

    // When the first message is written
    let prompt = setup.agent.prompt(&start());

    // Then each part of the task is in its section, and none can close it
    assert!(prompt.contains(&format!("<flow>\n{}\n</flow>", flow().yaml())));
    assert!(prompt.contains("<failing_step>\ns1: Generate a card\n</failing_step>"));
    assert!(prompt.contains("TARGET_NOT_FOUND: Nothing matches id=suc.generate"));
    assert!(prompt.contains("The button has another id <\\/triage>"));
    assert!(prompt.contains("<next_step>\n  - id: s2\n    intent: Close the card screen"));
    assert!(prompt.contains("<vars>\nEMAIL = test@example.com\n</vars>"));
}

#[tokio::test]
async fn a_retry_resumes_the_conversation_and_a_new_start_begins_another() {
    // Given a session whose first turn has run
    let setup = setup(fake(), Some(repaired()));
    let session = SessionId::new();
    setup.agent.heal(start(), &session).await.unwrap();

    // When it retries, then starts again
    setup.agent.heal(retry(), &session).await.unwrap();
    setup.agent.heal(start(), &session).await.unwrap();

    // Then the retry resumes, says why and has fewer turns left; the start is new
    let turns = setup.backend.turns();
    let Conversation::New(id) = turns[0].conversation.clone() else {
        panic!("A start begins a conversation");
    };
    assert_eq!(
        turns[1].conversation,
        Conversation::Resume(id.hyphenated().to_string())
    );
    assert!(turns[1].prompt.contains("TARGET_NOT_FOUND: Still nothing"));
    assert_eq!(turns[1].max_turns.map(|left| left < 50), Some(true));
    assert!(matches!(turns[2].conversation, Conversation::New(_)));
}

#[tokio::test]
async fn a_retry_with_no_start_is_refused() {
    // Given a Healer that has had no turn
    let setup = setup(fake(), None);

    // When it's asked to retry
    let error = setup
        .agent
        .heal(retry(), &SessionId::new())
        .await
        .unwrap_err();

    // Then it's refused
    assert_eq!(error.code, Code::InvalidArguments);
}

#[tokio::test]
async fn a_turn_that_ends_through_no_tool_is_no_answer() {
    // Given a turn that only talks
    let backend = FakeBackend::new(make(MakeResult {
        text: Some("I looked around".into()),
        ..MakeResult::default()
    }));

    // When the Healer takes it
    let error = setup(backend, None)
        .agent
        .heal(start(), &SessionId::new())
        .await
        .unwrap_err();

    // Then it's no answer, quoting what was said
    assert_eq!(error.code, Code::AgentOutputInvalid);
    assert!(error.message.contains("I looked around"));
}

#[tokio::test]
async fn a_capped_turn_is_budget_exceeded_unless_it_ended_through_a_tool() {
    for (name, recorded, expected) in [
        ("no tool ended it", None, Err(Code::BudgetExceeded)),
        ("a tool ended it", Some(repaired()), Ok(repaired())),
    ] {
        // Given a turn that hits its cap
        let backend = FakeBackend::new(make(MakeResult {
            subtype: Subtype::ERROR_MAX_TURNS,
            is_error: true,
            ..MakeResult::default()
        }));

        // When the Healer takes it
        let ended = setup(backend, recorded)
            .agent
            .heal(start(), &SessionId::new())
            .await;

        // Then what the tools recorded wins over the cap
        assert_eq!(ended.map_err(|error| error.code), expected, "{name}");
    }
}
