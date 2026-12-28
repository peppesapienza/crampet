//! What the roles that work on the device share: one conversation per session, resumed turn by
//! turn, Claude Code's caps over all of it, and its spend reported as it's known.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};
use uuid::Uuid;

use crate::backend::{AgentBackend, EventHandler};
use crate::claude_code::{
    ClaudeCodeEvent, ClaudeCodeResult, ClaudeModel, Conversation, McpServer, Session, SystemPrompt,
    Turn,
};
use crate::roles::{AgentRole, log_finished, log_started};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spend {
    pub turns: i64,
    pub usd: f64,
}

/// Where a role's host hears of its invocations.
#[async_trait]
pub(super) trait Reports: Send + Sync {
    async fn spent(&self, session: &SessionId, spend: Spend);
    async fn event(&self, session: &SessionId, event: ClaudeCodeEvent);
}

/// Each session's conversation with one role's agent. Clones share it.
#[derive(Debug, Clone, Default)]
pub(super) struct Conversations(Arc<Mutex<HashMap<SessionId, SessionState>>>);

/// A session's conversation with the agent, once one exists, and what all its invocations
/// spent: Claude Code's caps are the session's, not one invocation's.
#[derive(Debug, Default)]
struct SessionState {
    conversation: Option<Uuid>,
    turns: i64,
    usd: f64,
}

/// One turn of a conversation.
pub(super) struct ConversationTurn<'a> {
    pub role: AgentRole,
    /// Who answers, as error messages name it ("The Operator").
    pub name: &'a str,
    pub prompt: String,
    /// Whether it goes on with the session's conversation or begins a new one.
    pub resumes: bool,
    pub model: &'a ClaudeModel,
    pub tools: &'a McpServer,
    pub scratch_directory: &'a Path,
    pub max_budget_usd: Option<f64>,
    pub max_turns: Option<i64>,
}

/// How an invocation ran, before the role asks its tools how the turn ended.
pub(super) struct Invoked {
    result: ClaudeCodeResult,
    started: Option<Session>,
}

impl Invoked {
    /// For a turn the tools saw no end of: why it failed, if it did. `BUDGET_EXCEEDED` when
    /// Claude Code's caps stopped it, `AGENT_BACKEND_UNAVAILABLE` when it failed or Crampet's
    /// tools didn't connect. `Ok` gives the agent's last words.
    pub fn last_words(&self, name: &str, tools: &McpServer) -> Result<&str, CrampetError> {
        self.result.check_completed(name)?;
        if let Some(started) = self
            .started
            .as_ref()
            .filter(|started| !started.is_connected(&tools.name))
        {
            let status = started
                .mcp_servers
                .get(&tools.name)
                .map_or("not listed", |status| status.as_str());
            return Err(CrampetError::new(
                Code::AgentBackendUnavailable,
                format!("{name} couldn't reach Crampet's device tools ({status})"),
            )
            .with_hint("Run `crampet doctor`"));
        }
        Ok(self.result.text.as_deref().unwrap_or_default().trim())
    }
}

/// What one invocation's event handler saw, shared with `run`.
#[derive(Debug, Default)]
struct Invocation {
    session: Mutex<Option<Session>>,
    /// Whether its spend was accounted, from the `result` event or the return.
    accounted: AtomicBool,
}

impl Conversations {
    /// Runs `turn` with the role's system prompt and the session's tools as its only tools.
    ///
    /// `INVALID_ARGS` with nothing to resume, `BUDGET_EXCEEDED` once the session's caps are
    /// spent. A dropped turn still accounts its spend when Claude Code reports it on its way out.
    pub async fn run(
        &self,
        turn: ConversationTurn<'_>,
        session: &SessionId,
        backend: &dyn AgentBackend,
        reports: Arc<dyn Reports>,
    ) -> Result<Invoked, CrampetError> {
        let (conversation, spent) = self.state(&turn, session)?;
        let claude_turn = Turn {
            conversation: conversation.clone(),
            model: Some(turn.model.clone()),
            system_prompt: Some(SystemPrompt::Replacing(
                turn.role.system_prompt().to_owned(),
            )),
            mcp_server: Some(turn.tools.clone()),
            max_budget_usd: turn
                .max_budget_usd
                .map(|cap| left(cap - spent.usd, turn.name))
                .transpose()?,
            max_turns: turn
                .max_turns
                .map(|cap| left(cap - spent.turns, turn.name))
                .transpose()?,
            ..Turn::new(turn.prompt, turn.scratch_directory.join(turn.role.as_str()))
        };

        let invocation = Arc::new(Invocation::default());
        let accounting = Accounting {
            conversations: self.clone(),
            reports,
            invocation: Arc::clone(&invocation),
            conversation,
            session: *session,
        };
        let on_event = accounting.clone().event_handler();
        // A turn that died before its result has nothing to count.
        let started = log_started(turn.role, turn.model, Some(session));
        let run = backend.run_with_events(claude_turn, on_event).await;
        log_finished(turn.role, Some(session), started, &run);
        let result = run?;
        accounting.account(&result).await;
        let started = invocation
            .session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Ok(Invoked { result, started })
    }

    /// The conversation the turn runs in and what the session spent before it.
    fn state(
        &self,
        turn: &ConversationTurn<'_>,
        session: &SessionId,
    ) -> Result<(Conversation, Spend), CrampetError> {
        let sessions = self.lock();
        let state = sessions.get(session);
        let spent = Spend {
            turns: state.map_or(0, |state| state.turns),
            usd: state.map_or(0.0, |state| state.usd),
        };
        if !turn.resumes {
            // A new id on every start, so starting again after a failed first turn never
            // collides with a conversation Claude Code already saved.
            return Ok((Conversation::New(Uuid::new_v4()), spent));
        }
        let id = state.and_then(|state| state.conversation).ok_or_else(|| {
            CrampetError::new(
                Code::InvalidArguments,
                format!(
                    "{} has no conversation to resume in session {session}",
                    turn.name
                ),
            )
            .with_hint("Start it first")
        })?;
        Ok((Conversation::Resume(id.hyphenated().to_string()), spent))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, SessionState>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What it takes to report an invocation's events and count its spend once.
#[derive(Clone)]
struct Accounting {
    conversations: Conversations,
    reports: Arc<dyn Reports>,
    invocation: Arc<Invocation>,
    conversation: Conversation,
    session: SessionId,
}

impl Accounting {
    /// Passes each event to the host and accounts the result as it's reported, so a turn that
    /// fails or is dropped after its result still counts it.
    fn event_handler(self) -> EventHandler {
        Arc::new(move |event: ClaudeCodeEvent| {
            let accounting = self.clone();
            Box::pin(async move {
                let finished = match &event {
                    ClaudeCodeEvent::Started(started) => {
                        *accounting
                            .invocation
                            .session
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = Some(started.clone());
                        None
                    }
                    ClaudeCodeEvent::Finished(result) => Some(result.clone()),
                    _ => None,
                };
                accounting.reports.event(&accounting.session, event).await;
                if let Some(result) = finished {
                    accounting.account(&result).await;
                }
            })
        })
    }

    /// Adds what the invocation spent to the session's, for Claude Code's caps and the host's
    /// budget, once per invocation.
    async fn account(&self, result: &ClaudeCodeResult) {
        if self.invocation.accounted.swap(true, Ordering::SeqCst) {
            return;
        }
        let spend = Spend {
            turns: result.turns,
            usd: result.cost_usd,
        };
        {
            let mut sessions = self.conversations.lock();
            let state = sessions.entry(self.session).or_default();
            // Only once `claude` reported a result is there a conversation to resume.
            if let Conversation::New(id) = self.conversation {
                state.conversation = Some(id);
            }
            state.turns += spend.turns;
            state.usd += spend.usd;
        }
        self.reports.spent(&self.session, spend).await;
    }
}

/// What's left of a cap, refused once it's spent: Claude Code would stop at once anyway.
fn left<Amount: PartialOrd + Default>(amount: Amount, name: &str) -> Result<Amount, CrampetError> {
    if amount > Amount::default() {
        Ok(amount)
    } else {
        Err(CrampetError::new(
            Code::BudgetExceeded,
            format!("{name}'s budget for this session is spent"),
        ))
    }
}
