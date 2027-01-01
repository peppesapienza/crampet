//! The live agents of a heal session (docs/06-agents.md §1): Triage and the Healer on the agent
//! backend, the Healer through Crampet's heal tools on the session's device.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use crampet_agent_tools::{
    AgentToolServer, DangerousLabels, DeviceTools, DeviceToolsOptions, PatchCheck, SecretScope,
    TraceRecorder, TurnEnd,
};
use crampet_agents::claude_code::{ClaudeCodeEvent, ClaudeModel, McpServer};
use crampet_agents::roles::{HealerHost, Spend};
use crampet_agents::{AgentRole, HealerAgent, TriagerAgent};
use crampet_flows::{Flow, FlowPatch};
use crampet_healing::{HealOutcome, HealPatch, HealTurn, Healer, Triager};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};
use crampet_projects::config::AgentRole as ConfigRole;
use serde_json::Value;

use super::ports::{HealAgents, HealBench, HealLog, HealingAdapters};
use crate::trace_log::TraceLog;

/// The adapters `Engine` heals with unless a test replaces them.
pub(crate) struct LiveHealing;

#[async_trait]
impl HealingAdapters for LiveHealing {
    async fn agents(&self, bench: HealBench) -> Result<Box<dyn HealAgents>, CrampetError> {
        Ok(Box::new(Agents::on(bench).await?))
    }
}

/// One session's agents.
struct Agents {
    triager: TriagerAgent,
    healer: SessionHealer,
    server: AgentToolServer,
}

impl Agents {
    /// Serves the heal tools on the bench's device and points the Healer at them.
    async fn on(bench: HealBench) -> Result<Self, CrampetError> {
        let mut known = HashMap::new();
        for name in &bench.secret_names {
            known.insert(name.clone(), bench.secrets.secret(name).await?);
        }
        let scope = SecretScope::new(known);
        let recorder = Arc::new(TraceRecorder::new(scope.clone()));
        let tools = DeviceTools::with_options(
            Arc::clone(&bench.device),
            DeviceToolsOptions {
                relauncher: Some(Arc::clone(&bench.relauncher)),
                secrets: Some(Arc::clone(&bench.secrets)),
                scope: scope.clone(),
                recorder: Some(Arc::clone(&recorder)),
                dangerous_labels: DangerousLabels::new(&bench.project.config.dangerous_labels),
            },
        );
        let task = Task::default();
        let budget = bench.log.budget();
        let server = AgentToolServer::default();
        let endpoint = server
            .open_session(
                tools.heal_tools(task.patch_check())?,
                scope,
                Some(Arc::clone(&budget)),
            )
            .await?;
        let trace = Arc::new(TraceLog::new(
            recorder,
            Arc::clone(bench.log.session()),
            None,
        ));

        let model = model(&bench, ConfigRole::Healer, AgentRole::Healer);
        let host = Arc::new(Host {
            tools: tools.clone(),
            task: task.clone(),
            trace: Arc::clone(&trace),
            log: Arc::clone(&bench.log),
            model: model.clone(),
        });
        let mut agent = HealerAgent::new(
            Arc::clone(&bench.backend),
            McpServer::new(endpoint.url, endpoint.token),
            &bench.scratch,
            host,
        );
        agent.model = model;
        // Past the tool layer's limits, so the agent has room to end its turn (D38).
        agent.max_budget_usd = Some(budget.budget.max_usd * 1.2);
        agent.max_turns = Some(budget.budget.max_turns + 10);
        agent.variables.clone_from(&bench.variables);

        Ok(Self {
            triager: triager(&bench),
            healer: SessionHealer {
                agent,
                tools,
                task,
                trace,
            },
            server,
        })
    }
}

#[async_trait]
impl HealAgents for Agents {
    fn triager(&self) -> &dyn Triager {
        &self.triager
    }

    fn healer(&self) -> &dyn Healer {
        &self.healer
    }

    async fn stop(&self) {
        self.server.stop().await;
    }
}

/// The role's model: `agents.<role>.model`, else its default (D12).
fn model(bench: &HealBench, role: ConfigRole, agent: AgentRole) -> ClaudeModel {
    let model = bench.project.config.agents().get(role).model;
    model.map_or_else(|| agent.default_model(), ClaudeModel::new)
}

/// Triage, logging the model it started on and what it spent.
fn triager(bench: &HealBench) -> TriagerAgent {
    let mut triager = TriagerAgent::new(Arc::clone(&bench.backend), &bench.scratch);
    triager.model = model(bench, ConfigRole::Triage, AgentRole::Triage);
    let log = Arc::clone(&bench.log);
    let requested = triager.model.clone();
    triager.on_event = Arc::new(move |event| {
        match event {
            ClaudeCodeEvent::Started(info) => {
                let model = info.model.as_ref().unwrap_or(&requested);
                log.started(AgentRole::Triage, model.as_str());
            }
            ClaudeCodeEvent::Finished(result) => {
                log.spent(AgentRole::Triage, result.turns, result.cost_usd);
            }
            _ => {}
        }
        Box::pin(async {})
    });
    triager
}

/// The flow the Healer is repairing, as the last `Start` gave it: what a proposed patch is
/// checked against and applies to.
#[derive(Clone, Default)]
struct Task(Arc<Mutex<Option<Flow>>>);

impl Task {
    fn set(&self, flow: Flow) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(flow);
    }

    /// `operations` as a patch a heal may propose; why not, in words for the agent.
    fn patch(&self, operations: &Value) -> Result<HealPatch, String> {
        let flow = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let flow = flow.as_ref().ok_or("There is no flow to patch")?;
        let patch: FlowPatch =
            serde_json::from_value(operations.clone()).map_err(|error| error.to_string())?;
        HealPatch::new(patch, flow, HealPatch::DEFAULT_MAX_OPERATIONS)
            .map_err(|violation| violation.to_string())
    }

    fn patch_check(&self) -> PatchCheck {
        let task = self.clone();
        Arc::new(move |operations| task.patch(operations).map(drop))
    }
}

/// The Healer with each turn's tools started clean and its actions kept.
struct SessionHealer {
    agent: HealerAgent,
    tools: DeviceTools,
    task: Task,
    trace: Arc<TraceLog>,
}

#[async_trait]
impl Healer for SessionHealer {
    async fn heal(&self, turn: HealTurn, session: &SessionId) -> Result<HealOutcome, CrampetError> {
        if let HealTurn::Start(task) = &turn {
            self.task.set(task.flow.clone());
        }
        self.tools.begin_turn();
        let outcome = self.agent.heal(turn, session).await;
        // The turn's actions are kept however it ended.
        self.trace.save().await?;
        outcome
    }
}

/// What the Healer's turns are told and record.
struct Host {
    tools: DeviceTools,
    task: Task,
    trace: Arc<TraceLog>,
    log: Arc<HealLog>,
    model: ClaudeModel,
}

#[async_trait]
impl HealerHost for Host {
    async fn outcome(&self, _: &SessionId) -> Result<Option<HealOutcome>, CrampetError> {
        match self.tools.take_turn_end() {
            Some(TurnEnd::Proposed { operations, reason }) => {
                // The tool took it only once it passed this check.
                let patch = self
                    .task
                    .patch(&operations)
                    .map_err(|refusal| CrampetError::new(Code::AgentOutputInvalid, refusal))?;
                Ok(Some(HealOutcome::Repaired {
                    patch: Box::new(patch),
                    reason,
                }))
            }
            Some(TurnEnd::Unreachable { tried }) => Ok(Some(HealOutcome::Unreachable { tried })),
            // An Operator's ends; the heal tools have neither.
            Some(TurnEnd::Finished { .. } | TurnEnd::Asked { .. }) | None => Ok(None),
        }
    }

    async fn spent(&self, _: &SessionId, spend: Spend) {
        self.log.spent(AgentRole::Healer, spend.turns, spend.usd);
    }

    async fn event(&self, _: &SessionId, event: ClaudeCodeEvent) {
        match event {
            ClaudeCodeEvent::Started(info) => {
                let model = info.model.as_ref().unwrap_or(&self.model);
                self.log.started(AgentRole::Healer, model.as_str());
            }
            ClaudeCodeEvent::Assistant(contents) => {
                self.log.said(AgentRole::Healer, &contents);
            }
            // Narration: a log that can't be written fails the session at its next state change.
            ClaudeCodeEvent::ToolResults(_) => {
                let _ = self.trace.log().await;
            }
            ClaudeCodeEvent::Retrying { .. }
            | ClaudeCodeEvent::Finished(_)
            | ClaudeCodeEvent::Other(_) => {}
        }
    }
}
