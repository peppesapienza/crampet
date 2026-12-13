//! A running authoring session's `AuthoringSession` and both sides that
//! move it. The pipeline feeds in what the agents and the device returned (`apply`, `asked`), and
//! `Engine::reply` the human's replies (`reply`). Every input is logged before the call returns,
//! so a reply that returned is in the log, and one that failed (`INVALID_ARGS`) changed nothing.
//!
//! The pipeline waits for the human with `wait_for_reply`: a reply wakes it, and it reads what to
//! do from the session's state, so a reply that came before it waited is never lost or taken
//! twice. What a reply hands the agents (a revision, an answer, feedback) waits here until the
//! pipeline takes it.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crampet_agent_tools::DangerousLabels;
use crampet_authoring::session::{Input, State};
use crampet_authoring::{AuthoringEvent, AuthoringSession, ExplorationTurn, Plan, Revision};
use crampet_flows::Flow;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use tokio::sync::Notify;

use crate::authoring_request::AuthoringReply;
use crate::live_session::LiveSession;
use crate::session_event::authoring::AuthoringState;
use crate::session_event::{LogLevel, SessionEvent};

/// Writes the draft to the project's flows and returns its path under `.crampet/flows`.
pub(crate) type SaveFlow = Arc<
    dyn Fn(Flow) -> Pin<Box<dyn Future<Output = Result<String, CrampetError>> + Send>>
        + Send
        + Sync,
>;

pub(crate) struct AuthoringControl {
    pub(crate) log: Arc<LiveSession>,
    flow_id: FlowId,
    environment: Option<String>,
    inner: Mutex<Inner>,
    /// Wakes the pipeline once per reply: one stored permit, as Swift's stream buffering the
    /// newest; a wake-up that finds nothing new is harmless.
    wake_ups: Notify,
    save: SaveFlow,
    /// Held by the save under way, which `end` waits for: a flow on disk is a saved session.
    saving: Arc<tokio::sync::Mutex<()>>,
}

struct Inner {
    session: AuthoringSession,
    revision: Option<Revision>,
    turn: Option<ExplorationTurn>,
    /// The session's tools' guard, once exploring: what a confirming answer allows.
    dangerous: Option<DangerousLabels>,
    /// The labels the last question asks the human to confirm.
    confirmable: Vec<String>,
    is_saving: bool,
    has_ended: bool,
}

impl AuthoringControl {
    pub(crate) fn new(
        log: Arc<LiveSession>,
        session: AuthoringSession,
        flow_id: FlowId,
        environment: Option<String>,
        save: SaveFlow,
    ) -> Self {
        Self {
            log,
            flow_id,
            environment,
            inner: Mutex::new(Inner {
                session,
                revision: None,
                turn: None,
                dangerous: None,
                confirmable: Vec::new(),
                is_saving: false,
                has_ended: false,
            }),
            wake_ups: Notify::new(),
            save,
            saving: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn session(&self) -> AuthoringSession {
        self.inner().session.clone()
    }

    /// Logs the session's first events, those `AuthoringSession::start` returned.
    pub(crate) fn started(&self, events: &[AuthoringEvent]) -> Result<(), CrampetError> {
        let inner = self.inner();
        self.record(&inner, events, &[], "")
    }

    // The pipeline's side

    /// Applies an agent's or Engine's result. `INVALID_ARGS` when the session refuses it (a plan
    /// reusing a flow the project lacks), `STORAGE_FAILED` when the log can't be written.
    pub(crate) fn apply(&self, input: Input) -> Result<(), CrampetError> {
        let mut inner = self.inner();
        let events = inner.session.handle(input)?;
        self.record(&inner, &events, &[], "")
    }

    /// The Operator asked `question`; the dangerous labels its tools refused in the turn are what
    /// the answer may allow.
    pub(crate) fn asked(&self, question: String) -> Result<(), CrampetError> {
        let mut inner = self.inner();
        let events = inner.session.handle(Input::Asked { question })?;
        inner.confirmable = inner
            .dangerous
            .as_ref()
            .map_or_else(Vec::new, DangerousLabels::take_refused);
        self.record(&inner, &events, &[], "")
    }

    /// Exploration starts on `plan`, the Operator's first turn, with `dangerous` its tools' guard.
    pub(crate) fn exploring(&self, dangerous: DangerousLabels, plan: Plan) {
        let mut inner = self.inner();
        inner.dangerous = Some(dangerous);
        inner.turn = Some(ExplorationTurn::Start(plan));
    }

    /// The plan the human sent back and why, once.
    pub(crate) fn take_revision(&self) -> Option<Revision> {
        self.inner().revision.take()
    }

    /// The Operator's next turn, once: the first, then from the human's answer or feedback.
    pub(crate) fn take_turn(&self) -> Option<ExplorationTurn> {
        self.inner().turn.take()
    }

    /// Returns at the next reply, or at once when one came since the last wait; `false` once the
    /// session has ended.
    pub(crate) async fn wait_for_reply(&self) -> bool {
        if self.inner().has_ended {
            return false;
        }
        self.wake_ups.notified().await;
        !self.inner().has_ended
    }

    /// Ends a session that hasn't ended: `cancelled`, or `failed` with `error`.
    pub(crate) async fn end(&self, error: Option<CrampetError>) -> Result<(), CrampetError> {
        self.inner().has_ended = true;
        self.wake_ups.notify_one();
        drop(self.saving.lock().await);
        let mut inner = self.inner();
        if inner.session.state().is_terminal() {
            return Ok(());
        }
        let input = error.map_or(Input::Cancel, Input::Fail);
        let events = inner.session.handle(input)?;
        self.record(&inner, &events, &[], "")
    }

    // The human's side

    /// `INVALID_ARGS` for a reply the session's state doesn't take, an invalid plan, a
    /// confirmation with nothing to confirm or a save already under way; what saving fails with
    /// (`FLOW_INVALID`), which leaves the session waiting to save; `STORAGE_FAILED`.
    pub(crate) async fn reply(self: &Arc<Self>, reply: AuthoringReply) -> Result<(), CrampetError> {
        if reply == AuthoringReply::Save {
            self.save_draft().await?;
            self.wake_ups.notify_one();
            return Ok(());
        }
        let mut inner = self.inner();
        let mut confirmed: Vec<String> = Vec::new();
        let input = match reply {
            AuthoringReply::EditPlan(plan) => Input::EditPlan(plan.plan()?),
            AuthoringReply::RevisePlan { feedback } => Input::RevisePlan { feedback },
            AuthoringReply::ApprovePlan => Input::ApprovePlan,
            AuthoringReply::Answer { answer, confirming } => {
                if confirming {
                    if inner.confirmable.is_empty() || inner.session.state() != State::NeedsInput {
                        return Err(CrampetError::new(
                            Code::InvalidArguments,
                            "The question asks to confirm nothing",
                        )
                        .with_hint("Answer it without confirming"));
                    }
                    confirmed.clone_from(&inner.confirmable);
                }
                Input::Answer(answer)
            }
            AuthoringReply::RejectRecording { feedback } => Input::RejectRecording { feedback },
            AuthoringReply::ApproveRecording => Input::ApproveRecording,
            AuthoringReply::Save => unreachable!("saved above"),
        };
        // Checked before anything below changes, so a refused reply leaves no trace.
        let before = inner.session.plan().cloned();
        let events = inner.session.handle(input.clone())?;
        match input {
            // `planned` set it before review.
            Input::RevisePlan { feedback } => {
                if let Some(plan) = before {
                    inner.revision = Some(Revision { plan, feedback });
                }
            }
            Input::Answer(answer) => {
                inner.turn = Some(ExplorationTurn::Answer(answer));
                if let Some(dangerous) = &inner.dangerous {
                    for label in &confirmed {
                        dangerous.confirm(label);
                    }
                }
                inner.confirmable.clear();
            }
            Input::RejectRecording { feedback } => {
                inner.turn = Some(ExplorationTurn::Feedback(feedback));
            }
            _ => {}
        }
        self.record(&inner, &events, &confirmed, "")?;
        drop(inner);
        self.wake_ups.notify_one();
        Ok(())
    }

    /// Writes the draft and logs it saved, refusing a second save while one is under way.
    async fn save_draft(self: &Arc<Self>) -> Result<(), CrampetError> {
        let draft = {
            let mut inner = self.inner();
            let draft = inner.session.draft().cloned();
            match draft {
                Some(draft) if inner.session.state() == State::AwaitingSave && !inner.is_saving => {
                    inner.is_saving = true;
                    draft
                }
                _ => {
                    return Err(CrampetError::new(
                        Code::InvalidArguments,
                        format!(
                            "Can't save the flow while the authoring session is {}",
                            inner.session.state()
                        ),
                    ));
                }
            }
        };
        // A task of its own, so a cancel can't come between the write and the state that says
        // so: `end` waits for it, and dropping the reply's future (Ctrl-C) doesn't stop it
        // halfway.
        let control = Arc::clone(self);
        let guard = Arc::clone(&self.saving).lock_owned().await;
        let task = tokio::spawn(async move {
            let _guard = guard;
            let id = draft.id.clone();
            let saved = (control.save)(draft).await.and_then(|path| {
                let mut inner = control.inner();
                let events = inner.session.handle(Input::Saved(id))?;
                control.record(&inner, &events, &[], &path)
            });
            control.inner().is_saving = false;
            saved
        });
        task.await.map_err(|error| {
            CrampetError::new(Code::Internal, format!("Saving the flow failed: {error}"))
        })?
    }

    // The log

    /// Logs `events` in the log's types; `failed` rides on the state change that follows it.
    fn record(
        &self,
        inner: &Inner,
        events: &[AuthoringEvent],
        confirmed: &[String],
        saved_path: &str,
    ) -> Result<(), CrampetError> {
        let mut failure: Option<CrampetError> = None;
        for event in events {
            let logged = match event {
                AuthoringEvent::QuestionAsked(question) => Some(SessionEvent::QuestionAsked {
                    question: question.clone(),
                    confirms: inner.confirmable.clone(),
                }),
                AuthoringEvent::QuestionAnswered(answer) => Some(SessionEvent::QuestionAnswered {
                    answer: answer.clone(),
                    confirmed: confirmed.to_vec(),
                }),
                AuthoringEvent::FlowSaved(id) => Some(SessionEvent::FlowSaved {
                    flow_id: id.clone(),
                    path: saved_path.to_owned(),
                }),
                AuthoringEvent::Failed(error) => {
                    failure = Some(error.clone());
                    None
                }
                AuthoringEvent::StateChanged(State::Failed) => {
                    Some(SessionEvent::AuthoringStateChanged {
                        state: AuthoringState::Failed,
                        error: failure.clone(),
                    })
                }
                other => SessionEvent::authoring(
                    other,
                    &self.flow_id,
                    inner.session.project_id(),
                    self.environment.as_ref(),
                ),
            };
            if let AuthoringEvent::StateChanged(state) = event {
                tracing::info!(session = %self.log.id, state = ?state, "authoring state changed");
            }
            if let Some(logged) = logged {
                self.log.record(&logged)?;
            }
            // Warnings, not refusals: the human decides at the save (O9).
            if let AuthoringEvent::DraftSynthesized { flow, .. } = event {
                for warning in flow.coverage_warnings() {
                    self.log.record(&SessionEvent::Log {
                        level: LogLevel::Warning,
                        message: format!("The draft: {warning}"),
                    })?;
                }
            }
        }
        Ok(())
    }
}
