use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use crampet_authoring::{ExplorationOutcome, ExplorationTurn, Explorer, Plan};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SessionId};
use uuid::Uuid;

use crate::backend::{AgentBackend, EventHandler};
use crate::claude_code::{
    ClaudeCodeEvent, ClaudeCodeResult, ClaudeModel, Conversation, McpServer, Session, SystemPrompt,
    Turn,
};
use crate::roles::{AgentRole, log_finished, log_started, numbered, section};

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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spend {
    pub turns: i64,
    pub usd: f64,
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
    sessions: Arc<Mutex<HashMap<SessionId, SessionState>>>,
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

/// A session's conversation with the agent, once one exists, and what all its invocations
/// spent: Claude Code's caps are the session's, not one invocation's.
#[derive(Debug, Default)]
struct SessionState {
    conversation: Option<Uuid>,
    turns: i64,
    usd: f64,
}

/// What one invocation's event handler saw, shared with `explore`.
#[derive(Debug, Default)]
struct Invocation {
    session: Mutex<Option<Session>>,
    /// Whether its spend was accounted, from the `result` event or the return.
    accounted: AtomicBool,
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
            sessions: Arc::default(),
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

    /// Passes each event to the host and accounts the result as it's reported, so a turn that
    /// fails or is dropped after its result still counts it.
    fn event_handler(
        &self,
        invocation: &Arc<Invocation>,
        conversation: &Conversation,
        session: SessionId,
    ) -> EventHandler {
        let (invocation, host, sessions) = (
            Arc::clone(invocation),
            Arc::clone(&self.host),
            Arc::clone(&self.sessions),
        );
        let conversation = conversation.clone();
        Arc::new(move |event: ClaudeCodeEvent| {
            let (invocation, host, sessions) = (
                Arc::clone(&invocation),
                Arc::clone(&host),
                Arc::clone(&sessions),
            );
            let conversation = conversation.clone();
            Box::pin(async move {
                let finished = match &event {
                    ClaudeCodeEvent::Started(started) => {
                        *invocation
                            .session
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = Some(started.clone());
                        None
                    }
                    ClaudeCodeEvent::Finished(result) => Some(result.clone()),
                    _ => None,
                };
                host.event(&session, event).await;
                // Accounted as it's reported, so a turn that fails or is dropped after its
                // result still counts it.
                if let Some(result) = finished {
                    account(
                        &sessions,
                        host.as_ref(),
                        &invocation,
                        &result,
                        &conversation,
                        &session,
                    )
                    .await;
                }
            })
        })
    }

    /// The conversation the turn runs in and what the session spent before it.
    fn state(
        &self,
        turn: &ExplorationTurn,
        session: &SessionId,
    ) -> Result<(Conversation, Spend), CrampetError> {
        let sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        let state = sessions.get(session);
        let spent = Spend {
            turns: state.map_or(0, |state| state.turns),
            usd: state.map_or(0.0, |state| state.usd),
        };
        match turn {
            // A new id on every start, so starting again after a failed first turn never
            // collides with a conversation Claude Code already saved.
            ExplorationTurn::Start(_) => Ok((Conversation::New(Uuid::new_v4()), spent)),
            ExplorationTurn::Answer(_) | ExplorationTurn::Feedback(_) => {
                let id = state.and_then(|state| state.conversation).ok_or_else(|| {
                    CrampetError::new(
                        Code::InvalidArguments,
                        format!("The Operator has no conversation to resume in session {session}"),
                    )
                    .with_hint("Start the exploration first")
                })?;
                Ok((Conversation::Resume(id.hyphenated().to_string()), spent))
            }
        }
    }
}

/// Adds what an invocation spent to the session's, for Claude Code's caps and the host's budget,
/// once per invocation.
async fn account(
    sessions: &Mutex<HashMap<SessionId, SessionState>>,
    host: &dyn OperatorHost,
    invocation: &Invocation,
    result: &ClaudeCodeResult,
    conversation: &Conversation,
    session: &SessionId,
) {
    if invocation.accounted.swap(true, Ordering::SeqCst) {
        return;
    }
    let spend = Spend {
        turns: result.turns,
        usd: result.cost_usd,
    };
    {
        let mut sessions = sessions.lock().unwrap_or_else(PoisonError::into_inner);
        let state = sessions.entry(*session).or_default();
        // Only once `claude` reported a result is there a conversation to resume.
        if let Conversation::New(id) = conversation {
            state.conversation = Some(*id);
        }
        state.turns += spend.turns;
        state.usd += spend.usd;
    }
    host.spent(session, spend).await;
}

/// What's left of a cap, refused once it's spent: Claude Code would stop at once anyway.
fn left<Amount: PartialOrd + Default>(amount: Amount) -> Result<Amount, CrampetError> {
    if amount > Amount::default() {
        Ok(amount)
    } else {
        Err(CrampetError::new(
            Code::BudgetExceeded,
            "The Operator's budget for this session is spent",
        ))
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
        let prompt = self.prompt(&turn)?;
        let (conversation, spent) = self.state(&turn, session)?;
        let claude_turn = Turn {
            conversation: conversation.clone(),
            model: Some(self.model.clone()),
            system_prompt: Some(SystemPrompt::Replacing(
                AgentRole::Operator.system_prompt().to_owned(),
            )),
            mcp_server: Some(self.tools.clone()),
            max_budget_usd: self
                .max_budget_usd
                .map(|cap| left(cap - spent.usd))
                .transpose()?,
            max_turns: self
                .max_turns
                .map(|cap| left(cap - spent.turns))
                .transpose()?,
            ..Turn::new(
                prompt,
                self.scratch_directory.join(AgentRole::Operator.as_str()),
            )
        };

        let invocation = Arc::new(Invocation::default());
        let on_event = self.event_handler(&invocation, &conversation, *session);
        // A turn that died before its result has nothing to count.
        let started = log_started(AgentRole::Operator, &self.model, Some(session));
        let run = self.backend.run_with_events(claude_turn, on_event).await;
        log_finished(AgentRole::Operator, Some(session), started, &run);
        let result = run?;
        account(
            &self.sessions,
            self.host.as_ref(),
            &invocation,
            &result,
            &conversation,
            session,
        )
        .await;

        // The tools' record wins: an agent that called `finish` and then hit a cap still
        // finished.
        if let Some(outcome) = self.host.outcome(session).await? {
            return Ok(outcome);
        }
        result.check_completed("The Operator")?;
        let started = invocation
            .session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(started) = started.filter(|started| !started.is_connected(&self.tools.name)) {
            let status = started
                .mcp_servers
                .get(&self.tools.name)
                .map_or("not listed", |status| status.as_str());
            return Err(CrampetError::new(
                Code::AgentBackendUnavailable,
                format!("The Operator couldn't reach Crampet's device tools ({status})"),
            )
            .with_hint("Run `crampet doctor`"));
        }
        let said = result.text.as_deref().unwrap_or_default().trim();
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
