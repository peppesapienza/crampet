//! Heal sessions with the live agents: Triage and the Healer on a scripted backend, the Healer
//! through the heal tools over MCP, as `claude` reaches them.

use crate::heal;
use crate::mcp;

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use crampet_agents::claude_code::{
    Content, Conversation, McpServerStatus, Session, Subtype, TerminalReason, Usage,
};
use crampet_agents::{AgentBackend, ClaudeCodeEvent, ClaudeCodeResult, EventHandler, Turn};
use crampet_engine::Adapters;
use crampet_engine::session_event::{HealState, SessionEvent};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use heal::{Healed, Heals, tapping};
use mcp::Client;
use serde_json::json;

type HealerTurn = fn(Client) -> Pin<Box<dyn Future<Output = Vec<String>> + Send>>;

/// Triage answers "drift"; the Healer's turns are scripted, and return what the tools told them.
#[derive(Debug, Default, Clone)]
struct Scripted(Arc<Mutex<Script>>);

#[derive(Debug, Default)]
struct Script {
    turns: VecDeque<HealerTurn>,
    received: Vec<Turn>,
    told: Vec<String>,
}

impl Scripted {
    fn with(turns: &[HealerTurn]) -> Self {
        let scripted = Self::default();
        scripted.lock().turns.extend(turns);
        scripted
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Script> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn result(structured_output: Option<&str>) -> ClaudeCodeResult {
    ClaudeCodeResult {
        session_id: "abc".to_owned(),
        subtype: Some(Subtype::SUCCESS),
        is_error: false,
        text: Some("Done.".to_owned()),
        structured_output: structured_output.map(|output| output.as_bytes().to_vec()),
        cost_usd: 0.01,
        turns: 2,
        duration: Duration::from_secs(3),
        usage: Usage {
            input_tokens: 1,
            output_tokens: 1,
            cache_creation_input_tokens: 0,
            cache_read_input_tokens: 0,
        },
        terminal_reason: Some(TerminalReason::COMPLETED),
        permission_denials: 0,
    }
}

fn started(server: Option<&str>) -> ClaudeCodeEvent {
    let mcp_servers: BTreeMap<_, _> = server
        .map(|name| (name.to_owned(), McpServerStatus::CONNECTED))
        .into_iter()
        .collect();
    ClaudeCodeEvent::Started(Session {
        id: "abc".to_owned(),
        model: Some("claude-test".into()),
        version: None,
        tools: Vec::new(),
        mcp_servers,
        capabilities: Vec::new(),
        plugins: Vec::new(),
        api_key_source: Some("none".to_owned()),
    })
}

#[async_trait]
impl AgentBackend for Scripted {
    async fn run(&self, turn: Turn) -> Result<ClaudeCodeResult, CrampetError> {
        self.run_with_events(turn, crampet_agents::no_events())
            .await
    }

    async fn run_with_events(
        &self,
        turn: Turn,
        on_event: EventHandler,
    ) -> Result<ClaudeCodeResult, CrampetError> {
        self.lock().received.push(turn.clone());
        let Some(server) = turn.mcp_server else {
            let triage = r#"{"class":"drift","confidence":0.9,"rationale":"It was renamed"}"#;
            let answer = result(Some(triage));
            on_event(started(None)).await;
            on_event(ClaudeCodeEvent::Finished(answer.clone())).await;
            return Ok(answer);
        };
        on_event(started(Some(&server.name))).await;
        on_event(ClaudeCodeEvent::Assistant(vec![Content::Text(
            "Looking for the button.".to_owned(),
        )]))
        .await;
        let next = self.lock().turns.pop_front();
        if let Some(next) = next {
            let told = next(Client::connected(&server).await).await;
            self.lock().told.extend(told);
        }
        Ok(result(None))
    }
}

/// The ref `observe` gives the element that mentions `name`.
async fn reference(client: &Client, name: &str) -> String {
    let screen = client.call("observe", json!({})).await;
    screen
        .lines()
        .find(|line| line.contains(name))
        .and_then(|line| {
            line.split_whitespace()
                .find(|word| word.starts_with('e') && word[1..].parse::<u32>().is_ok())
        })
        .unwrap_or_default()
        .to_owned()
}

async fn propose(client: &Client, to: &str) -> String {
    let operations = json!([{
        "op": "replace",
        "path": "/steps/{id=s1}/tapOn/selector",
        "value": { "id": to },
    }]);
    let arguments = json!({"operations": operations, "reason": "The button is renamed"});
    client.call("propose_patch", arguments).await
}

/// Proposes dropping the step, which is refused, then taps the renamed button and repairs it.
fn repair(client: Client) -> Pin<Box<dyn Future<Output = Vec<String>> + Send>> {
    Box::pin(async move {
        let removal = json!({
            "operations": [{"op": "remove", "path": "/steps/{id=s1}"}],
            "reason": "Not needed",
        });
        let refused = client.call("propose_patch", removal).await;
        let button = reference(&client, "new").await;
        let tapped = client.call("tap", json!({ "ref": button })).await;
        vec![refused, tapped, propose(&client, "new").await]
    })
}

fn wrong(client: Client) -> Pin<Box<dyn Future<Output = Vec<String>> + Send>> {
    Box::pin(async move { vec![propose(&client, "gone").await] })
}

fn give_up(client: Client) -> Pin<Box<dyn Future<Output = Vec<String>> + Send>> {
    Box::pin(async move {
        let tried = json!({"tried": "There is no such button"});
        vec![client.call("report_unreachable", tried).await]
    })
}

/// One flow, `a.open`, that taps `old`, in an app that has renamed it to `new`.
async fn renamed(scripted: &Scripted) -> Heals {
    let backend = scripted.clone();
    let flows = [("a.open", tapping("a.open", &["old"]))];
    Heals::live(&flows, &["new"], |adapters| adapters.with_agents(backend)).await
}

async fn healed(heals: &Heals) -> Healed {
    let request = heals.failure(&["a.open"]).await;
    heals.healed(request).await
}

fn events(healed: &Healed) -> Vec<&SessionEvent> {
    healed.entries.iter().map(|entry| &entry.event).collect()
}

/// Gives each heal role a model of its own in `crampet.yaml`.
fn pin_models(heals: &Heals) {
    let yaml = heals.project.root.join(".crampet/crampet.yaml");
    let mut config = fs::read_to_string(&yaml).unwrap();
    config.push_str("agents:\n  triage: { model: haiku }\n  healer: { model: opus }\n");
    fs::write(&yaml, config).unwrap();
}

#[tokio::test]
async fn the_agents_repair_a_step_through_the_heal_tools() {
    // Given a Healer that first tries to drop the step, and a model per role
    let scripted = Scripted::with(&[repair]);
    let heals = renamed(&scripted).await;
    pin_models(&heals);

    // When it's healed
    let healed = healed(&heals).await;

    // Then the removal is refused and the repair proposed
    {
        let script = scripted.lock();
        let told = &script.told;
        assert!(told[0].contains("The patch was refused"), "{told:?}");
        assert!(told[1].starts_with("Tapped"), "{told:?}");
        let models: Vec<_> = script
            .received
            .iter()
            .map(|turn| turn.model.as_ref().unwrap().as_str())
            .collect();
        assert_eq!(models, ["haiku", "opus"]);
    }
    assert_eq!(healed.state(), HealState::Proposed);
    let proposal = heals.proposal(&healed.session).await.unwrap();
    assert!((proposal.cost_usd - 0.02).abs() < 1e-9);
    assert!(proposal.repairs.iter().all(|repair| {
        repair.reason == "The button is renamed"
            && repair.patch.patched.yaml().contains("id: \"new\"")
    }));

    // Then the Healer's turn is logged and its taps traced
    let events = events(&healed);
    assert!(events.iter().any(|event| matches!(
        event,
        SessionEvent::AgentStarted { role, model } if role == "healer" && model == "claude-test"
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        SessionEvent::AgentSaid { role, .. } if role == "healer"
    )));
    let folder = heals.sessions_folder().join(healed.session.to_string());
    let trace = fs::read_to_string(folder.join("trace.json")).unwrap();
    assert!(trace.contains("tap"));
}

#[tokio::test]
async fn a_failed_repair_is_retried_in_the_same_conversation() {
    // Given a Healer that is wrong, then right
    let scripted = Scripted::with(&[wrong, repair]);
    let heals = renamed(&scripted).await;

    // When it's healed
    let healed = healed(&heals).await;

    // Then the second turn resumes the first with what failed
    assert_eq!(healed.state(), HealState::Proposed);
    let received = &scripted.lock().received;
    assert!(matches!(received[2].conversation, Conversation::Resume(_)));
    assert!(received[2].prompt.contains("failed again"));
}

#[tokio::test]
async fn an_intent_the_healer_cant_reach_is_a_suspected_regression() {
    // Given a Healer that reports the step unreachable
    let scripted = Scripted::with(&[give_up]);
    let heals = renamed(&scripted).await;

    // When it's healed
    let healed = healed(&heals).await;

    // Then what it tried is logged
    assert_eq!(healed.state(), HealState::SuspectedRegression);
    assert!(events(&healed).iter().any(|event| matches!(
        event,
        SessionEvent::HealUnreachable { tried } if tried == "There is no such button"
    )));
}

#[tokio::test]
async fn adapters_without_a_fake_fail_a_turn_instead_of_starting_claude() {
    // Given live heal agents on a test's adapters
    let flows = [("a.open", tapping("a.open", &["old"]))];
    let heals = Heals::live(&flows, &["new"], |adapters| adapters).await;
    let drift = heals.failure(&["a.open"]).await;

    // When a drift is healed
    let healed = heals.healed(drift).await;

    // Then the turn fails and says why
    assert_eq!(healed.state(), HealState::NeedsHuman);
    let log = format!("{:?}", healed.entries);
    assert!(
        log.contains("This test started an agent without a fake"),
        "{log}"
    );
}

#[tokio::test]
async fn without_claude_only_a_cause_the_rules_decide_is_healed() {
    // Given a `claude` that isn't there, whatever this machine has
    let flows = [("a.open", tapping("a.open", &["old"]))];
    let heals = Heals::live(&flows, &["new"], Adapters::with_claude).await;
    let settings = heals.engine.configuration().settings();
    fs::write(&settings, r#"{"claudePath":"/nonexistent/claude"}"#).unwrap();

    // When a drift is healed
    let drift = heals.failure(&["a.open"]).await;
    let refused = heals.engine.start_heal(&heals.project, drift).await;

    // Then it's refused before a session starts
    let error = refused.unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert!(error.hint.is_some());
    assert_eq!(heals.recorded().await, 0);

    // When a crash is healed
    heals.crash_the_app();
    let crash = heals.failure(&["a.open"]).await;
    let healed = heals.healed(crash).await;

    // Then it needs no agent
    assert_eq!(healed.state(), HealState::SuspectedRegression);
}
