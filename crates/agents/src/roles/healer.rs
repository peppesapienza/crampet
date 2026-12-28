use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_flows::Step;
use crampet_healing::{HealOutcome, HealTask, HealTurn, Healer};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};

use crate::backend::AgentBackend;
use crate::claude_code::{ClaudeCodeEvent, ClaudeModel, McpServer};
use crate::roles::conversation::{ConversationTurn, Conversations, Reports, Spend};
use crate::roles::{AgentRole, section};

/// What only the host (Engine) can see or must record, as `OperatorHost` for the Operator.
#[async_trait]
pub trait HealerHost: Send + Sync {
    /// How the turn that just returned ended: what the session's tools recorded from
    /// `propose_patch` or `report_unreachable`, `None` when the agent called neither. The host
    /// starts each turn's tools clean (`DeviceTools::begin_turn`).
    async fn outcome(&self, session: &SessionId) -> Result<Option<HealOutcome>, CrampetError>;

    /// What each invocation spent, for the session's `ToolBudget` and cost.
    async fn spent(&self, session: &SessionId, spend: Spend) {
        let _ = (session, spend);
    }

    /// Every event of every invocation, for the event log; `system/init` names the model.
    async fn event(&self, session: &SessionId, event: ClaudeCodeEvent) {
        let _ = (session, event);
    }
}

/// The Healer on an agent backend: reaches the failing step's intent on the device through
/// Crampet's tools and proposes the patch (docs/06-agents.md §1). `Start` begins a conversation
/// and `Retry` resumes it.
///
/// One per heal session: it holds the session's tools, values and conversation.
pub struct HealerAgent {
    backend: Arc<dyn AgentBackend>,
    pub model: ClaudeModel,
    /// The session's MCP tool endpoint, serving `DeviceTools::heal_tools`.
    pub tools: McpServer,
    pub scratch_directory: PathBuf,
    /// Claude Code's own caps for the whole session (D38), past the `ToolBudget`'s so the agent
    /// has room to end its turn.
    pub max_budget_usd: Option<f64>,
    pub max_turns: Option<i64>,
    /// The values of the flow's `${vars}`, which the agent types as given. Never secrets.
    pub variables: BTreeMap<String, String>,
    host: Arc<dyn HealerHost>,
    conversations: Conversations,
}

impl std::fmt::Debug for HealerAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HealerAgent")
            .field("backend", &self.backend)
            .field("model", &self.model)
            .field("tools", &self.tools)
            .field("scratch_directory", &self.scratch_directory)
            .field("max_budget_usd", &self.max_budget_usd)
            .field("max_turns", &self.max_turns)
            .field("variables", &self.variables.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl HealerAgent {
    pub fn new(
        backend: Arc<dyn AgentBackend>,
        tools: McpServer,
        scratch_directory: impl Into<PathBuf>,
        host: Arc<dyn HealerHost>,
    ) -> Self {
        Self {
            backend,
            model: AgentRole::Healer.default_model(),
            tools,
            scratch_directory: scratch_directory.into(),
            max_budget_usd: None,
            max_turns: None,
            variables: BTreeMap::new(),
            host,
            conversations: Conversations::default(),
        }
    }

    /// The turn's message: the task, each part in a tag, as data; or why the last patch failed.
    pub fn prompt(&self, turn: &HealTurn) -> String {
        match turn {
            HealTurn::Start(task) => self.start_prompt(task),
            HealTurn::Retry(error) => [
                section(&[error.line()], "error"),
                "Your patch passed the checks, but the flow run with it failed again at this \
                 step, with that error, so the patch was dropped. The app is on the screen where \
                 it failed now. Look again, then propose a patch of the flow as you were first \
                 given it, or call `report_unreachable`."
                    .to_owned(),
            ]
            .join("\n"),
        }
    }

    fn start_prompt(&self, task: &HealTask) -> String {
        let intent = task
            .flow
            .step(task.step.as_str())
            .map_or("", |step| step.intent.as_str());
        let values: Vec<String> = self
            .variables
            .iter()
            .map(|(name, value)| format!("{name} = {value}"))
            .collect();
        let next: Vec<String> = task
            .next_step
            .iter()
            .map(|step| step_yaml(task, step))
            .collect();
        [
            section(&[task.flow.yaml()], "flow"),
            section(&[format!("{}: {intent}", task.step)], "failing_step"),
            section(&[task.error.line()], "error"),
            section(&[&task.rationale], "triage"),
            section(&next, "next_step"),
            section(&values, "vars"),
            "The app is on the screen where the step failed. Reach the step's intent, leave the \
             app where the next step expects it, then call `propose_patch`, or \
             `report_unreachable`."
                .to_owned(),
        ]
        .join("\n")
    }
}

/// `step` as a flow file writes it. It may be a caller's, so it's written in a flow of its own.
fn step_yaml(task: &HealTask, step: &Step) -> String {
    let yaml = task
        .flow
        .replacing_steps(vec![step.clone()])
        .map(|flow| flow.yaml());
    // One step is always a flow.
    yaml.ok()
        .and_then(|yaml| {
            let (_, steps) = yaml.split_once("\nsteps:\n")?;
            Some(steps.trim_end().to_owned())
        })
        .unwrap_or_else(|| step.intent.clone())
}

#[async_trait]
impl Reports for Arc<dyn HealerHost> {
    async fn spent(&self, session: &SessionId, spend: Spend) {
        self.as_ref().spent(session, spend).await;
    }

    async fn event(&self, session: &SessionId, event: ClaudeCodeEvent) {
        self.as_ref().event(session, event).await;
    }
}

#[async_trait]
impl Healer for HealerAgent {
    /// `BUDGET_EXCEEDED` when Claude Code's caps stop the turn or the session's are spent,
    /// `AGENT_BACKEND_UNAVAILABLE` when the turn fails or Crampet's tools didn't connect,
    /// `AGENT_OUTPUT_INVALID` when the agent stops without ending its turn through a tool, and
    /// `INVALID_ARGS` for a `Retry` before any `Start`.
    async fn heal(&self, turn: HealTurn, session: &SessionId) -> Result<HealOutcome, CrampetError> {
        let invoked = self
            .conversations
            .run(
                ConversationTurn {
                    role: AgentRole::Healer,
                    name: "The Healer",
                    prompt: self.prompt(&turn),
                    resumes: matches!(turn, HealTurn::Retry(_)),
                    model: &self.model,
                    tools: &self.tools,
                    scratch_directory: &self.scratch_directory,
                    max_budget_usd: self.max_budget_usd,
                    max_turns: self.max_turns,
                },
                session,
                self.backend.as_ref(),
                Arc::new(Arc::clone(&self.host)),
            )
            .await?;

        // As the Operator's: what the tools recorded wins over how the invocation ended.
        if let Some(outcome) = self.host.outcome(session).await? {
            return Ok(outcome);
        }
        let said = invoked.last_words("The Healer", &self.tools)?;
        Err(CrampetError::new(
            Code::AgentOutputInvalid,
            format!(
                "The Healer stopped without proposing a patch or reporting the step unreachable: \
                 {said}"
            ),
        ))
    }
}
