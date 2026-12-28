use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_authoring::{ExplorationOutcome, ExplorationTurn, Explorer, Plan};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SessionId};

use crate::backend::AgentBackend;
use crate::claude_code::{ClaudeCodeEvent, ClaudeModel, McpServer};
use crate::roles::conversation::{ConversationTurn, Conversations, Reports, Spend};
use crate::roles::{AgentRole, numbered, section};

/// What only the host (Engine) can see or must record. Agents never imports `AgentTools`
/// (boundary 3), so the tools' record comes back through it.
#[async_trait]
pub trait OperatorHost: Send + Sync {
    /// How the turn that just returned ended, as the session's tools recorded it: `finish` or
    /// `ask_user`, `None` when the agent called neither. The host starts each turn's tools clean
    /// (`DeviceTools.beginTurn`), so an earlier turn's end is never this one's.
    async fn outcome(
        &self,
        session: &SessionId,
    ) -> Result<Option<ExplorationOutcome>, CrampetError>;

    /// What each invocation spent, failed and dropped ones included, for the session's
    /// `ToolBudget`: each resumed invocation reports only its own.
    async fn spent(&self, session: &SessionId, spend: Spend) {
        let _ = (session, spend);
    }

    /// Every event of every invocation, for the UI's narration and the event log; `system/init`
    /// (`Started`) names the model the alias resolved to (D12).
    async fn event(&self, session: &SessionId, event: ClaudeCodeEvent) {
        let _ = (session, event);
    }
}

/// The Operator on an agent backend: walks an approved plan on the device through Crampet's MCP
/// tools, one `claude` invocation per turn, resuming one conversation (docs/06-agents.md §1).
///
/// One per authoring session: it holds the session's tools, values and conversation.
pub struct OperatorAgent {
    backend: Arc<dyn AgentBackend>,
    pub model: ClaudeModel,
    /// The session's MCP tool endpoint.
    pub tools: McpServer,
    /// Holds the role's working directory, always the same one so Claude Code's transcripts of
    /// the session land in one folder.
    pub scratch_directory: PathBuf,
    /// Claude Code's own caps for the whole session (D38), a backstop to `ToolBudget`: set them
    /// past its limits so the agent has room to call `finish`. Each invocation gets what's left.
    pub max_budget_usd: Option<f64>,
    pub max_turns: Option<i64>,
    /// The values of the plan's `${vars}`, which the agent types as given. Secrets are never
    /// passed: the prompt names them for `fill_secret` (boundary 7).
    pub variables: BTreeMap<String, String>,
    host: Arc<dyn OperatorHost>,
    conversations: Conversations,
}

impl std::fmt::Debug for OperatorAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The variables' values stay out: a plan's variables may be personal.
        f.debug_struct("OperatorAgent")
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

impl OperatorAgent {
    pub fn new(
        backend: Arc<dyn AgentBackend>,
        tools: McpServer,
        scratch_directory: impl Into<PathBuf>,
        host: Arc<dyn OperatorHost>,
    ) -> Self {
        Self {
            backend,
            model: AgentRole::Operator.default_model(),
            tools,
            scratch_directory: scratch_directory.into(),
            max_budget_usd: None,
            max_turns: None,
            variables: BTreeMap::new(),
            host,
            conversations: Conversations::default(),
        }
    }

    /// The turn's message. The first carries the approved plan; the person's and the project's
    /// text sits in tags, as data. Answers and feedback are short: the conversation has the rest.
    /// `INVALID_ARGS` for a plan variable with no value.
    pub fn prompt(&self, turn: &ExplorationTurn) -> Result<String, CrampetError> {
        Ok(match turn {
            ExplorationTurn::Start(plan) => self.start_prompt(plan)?,
            ExplorationTurn::Answer(answer) => [
                section(&[answer], "answer"),
                "That is the person's answer to your question. Go on with the plan from the \
                 current screen."
                    .to_owned(),
            ]
            .join("\n"),
            ExplorationTurn::Feedback(feedback) => [
                section(&[feedback], "feedback"),
                "The person rejected the recording for this reason, so it starts over: the app \
                 was launched again and the reused flows ran, so it's on the screen they end on. \
                 Walk the steps again from there, calling `mark_step` after each one and doing \
                 what the feedback asks, then call `finish` again."
                    .to_owned(),
            ]
            .join("\n"),
        })
    }

    fn start_prompt(&self, plan: &Plan) -> Result<String, CrampetError> {
        let values = plan
            .vars
            .iter()
            .map(|name| {
                self.variables
                    .get(name)
                    .map(|value| format!("{name} = {value}"))
                    .ok_or_else(|| {
                        CrampetError::new(
                            Code::InvalidArguments,
                            format!("The plan's variable `{name}` has no value"),
                        )
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let answers: Vec<String> = plan
            .open_questions
            .iter()
            .filter_map(|question| {
                question
                    .answer
                    .as_ref()
                    .map(|answer| format!("{} — {answer}", question.text))
            })
            .collect();
        let reused: Vec<&str> = plan.reused_flows.iter().map(FlowId::as_str).collect();
        Ok([
            section(&numbered(&plan.intents), "steps"),
            section(&reused, "reused_flows"),
            section(&answers, "answers"),
            section(&values, "vars"),
            section(&plan.secrets, "secrets"),
            "The reused flows already ran, so the app is on the screen they end on. Walk the \
             steps in order from the current screen, calling `mark_step` after each one. Type a \
             variable's value exactly as given; type a secret only with `fill_secret` and its \
             name."
                .to_owned(),
        ]
        .join("\n"))
    }
}

#[async_trait]
impl Reports for Arc<dyn OperatorHost> {
    async fn spent(&self, session: &SessionId, spend: Spend) {
        self.as_ref().spent(session, spend).await;
    }

    async fn event(&self, session: &SessionId, event: ClaudeCodeEvent) {
        self.as_ref().event(session, event).await;
    }
}

#[async_trait]
impl Explorer for OperatorAgent {
    /// Runs one turn: `Start` begins a new conversation, `Answer` and `Feedback` resume it.
    ///
    /// A turn the agent ends without `finish` or `ask_user` comes back as `Asked` with its last
    /// words: the human decides how it goes on, and the conversation can still resume.
    ///
    /// `INVALID_ARGS` for a resume before `Start` or a plan variable with no value,
    /// `BUDGET_EXCEEDED` when Claude Code's caps stop the turn or the session's are spent,
    /// `AGENT_BACKEND_UNAVAILABLE` when the turn fails or Crampet's tools didn't connect. A
    /// dropped turn still accounts its spend when Claude Code reports it on its way out.
    async fn explore(
        &self,
        turn: ExplorationTurn,
        session: &SessionId,
    ) -> Result<ExplorationOutcome, CrampetError> {
        let invoked = self
            .conversations
            .run(
                ConversationTurn {
                    role: AgentRole::Operator,
                    name: "The Operator",
                    prompt: self.prompt(&turn)?,
                    resumes: !matches!(turn, ExplorationTurn::Start(_)),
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

        // The tools' record wins: an agent that called `finish` and then hit a cap still
        // finished.
        if let Some(outcome) = self.host.outcome(session).await? {
            return Ok(outcome);
        }
        let said = invoked.last_words("The Operator", &self.tools)?;
        Ok(ExplorationOutcome::Asked {
            question: if said.is_empty() {
                "The Operator stopped without finishing or asking anything. How should it go on?"
                    .to_owned()
            } else {
                said.to_owned()
            },
        })
    }
}
