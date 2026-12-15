//! The payloads of an authoring session's events, in the log's
//! own types (D46): Authoring's `Plan` and `AuthoringSession`'s state and Device's trace can
//! change without changing the format.

use crampet_authoring::session::State;
use crampet_authoring::{AuthoringEvent, Plan};
use crampet_device::ElementFingerprint;
use crampet_device::trace::{self, AlertResponse, Entry, Kind, Outcome, WaitState};
use crampet_primitives::{FlowId, ProjectId, SecretRedaction};
use serde::{Deserialize, Serialize};

use super::{FlowText, SessionEvent};

/// Where an authoring session is (docs/03-domain-model.md, Authoring session).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuthoringState {
    Planning,
    AwaitingPlanReview,
    Preparing,
    Exploring,
    NeedsInput,
    AwaitingReview,
    Synthesizing,
    Verifying,
    AwaitingSave,
    Done,
    Failed,
    Cancelled,
}

impl AuthoringState {
    pub const ALL: [AuthoringState; 12] = [
        AuthoringState::Planning,
        AuthoringState::AwaitingPlanReview,
        AuthoringState::Preparing,
        AuthoringState::Exploring,
        AuthoringState::NeedsInput,
        AuthoringState::AwaitingReview,
        AuthoringState::Synthesizing,
        AuthoringState::Verifying,
        AuthoringState::AwaitingSave,
        AuthoringState::Done,
        AuthoringState::Failed,
        AuthoringState::Cancelled,
    ];

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            AuthoringState::Done | AuthoringState::Failed | AuthoringState::Cancelled
        )
    }

    /// Whether the session waits for the human's reply.
    pub fn awaits_reply(self) -> bool {
        matches!(
            self,
            AuthoringState::AwaitingPlanReview
                | AuthoringState::NeedsInput
                | AuthoringState::AwaitingReview
                | AuthoringState::AwaitingSave
        )
    }
}

/// A plan as the Planner proposed it or the human edited it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanRecord {
    pub intents: Vec<String>,
    pub reused_flows: Vec<FlowId>,
    pub vars: Vec<String>,
    pub secrets: Vec<String>,
    pub questions: Vec<PlanQuestion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlanQuestion {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

impl PlanRecord {
    pub(crate) fn redacting(&self, redaction: &SecretRedaction) -> Self {
        Self {
            intents: self
                .intents
                .iter()
                .map(|intent| redaction.redacting(intent))
                .collect(),
            questions: self
                .questions
                .iter()
                .map(|question| PlanQuestion {
                    text: redaction.redacting(&question.text),
                    answer: question.answer.as_ref().map(|a| redaction.redacting(a)),
                })
                .collect(),
            ..self.clone()
        }
    }
}

/// A traced device tool call, summarised: the tool, what it acted on and how it went.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TraceAction {
    pub tool: String,
    /// The element, as `button “Continue”` or `#home.next`, if the call had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// What it typed (never a secret's value: `fill_secret` shows the name), the direction, the
    /// alert's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub outcome: TraceOutcome,
    /// Why it `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TraceOutcome {
    Changed,
    Unchanged,
    TimedOut,
    Failed,
}

impl TraceAction {
    pub(crate) fn redacting(&self, redaction: &SecretRedaction) -> Self {
        let redact = |text: &Option<String>| text.as_ref().map(|t| redaction.redacting(t));
        Self {
            tool: self.tool.clone(),
            target: redact(&self.target),
            detail: redact(&self.detail),
            outcome: self.outcome,
            message: redact(&self.message),
        }
    }
}

impl PlanRecord {
    /// This plan with `answers` given to its questions, by question text.
    #[must_use]
    pub fn answering(&self, answers: &std::collections::HashMap<String, String>) -> Self {
        Self {
            questions: self
                .questions
                .iter()
                .map(|question| PlanQuestion {
                    text: question.text.clone(),
                    answer: answers
                        .get(&question.text)
                        .cloned()
                        .or_else(|| question.answer.clone()),
                })
                .collect(),
            ..self.clone()
        }
    }

    /// The edited plan, refused (`INVALID_ARGS`) when it breaks `Plan`'s invariants.
    pub(crate) fn plan(&self) -> Result<Plan, crampet_primitives::CrampetError> {
        Plan::with(
            self.intents.clone(),
            self.reused_flows.clone(),
            self.vars.clone(),
            self.secrets.clone(),
            self.questions
                .iter()
                .map(|question| crampet_authoring::plan::Question {
                    text: question.text.clone(),
                    answer: question.answer.clone(),
                })
                .collect(),
        )
    }
}

impl From<&Plan> for PlanRecord {
    fn from(plan: &Plan) -> Self {
        Self {
            intents: plan.intents.clone(),
            reused_flows: plan.reused_flows.clone(),
            vars: plan.vars.clone(),
            secrets: plan.secrets.clone(),
            questions: plan
                .open_questions
                .iter()
                .map(|question| PlanQuestion {
                    text: question.text.clone(),
                    answer: question.answer.clone(),
                })
                .collect(),
        }
    }
}

impl From<&trace::Action> for TraceAction {
    fn from(action: &trace::Action) -> Self {
        let detail = match action.kind() {
            Kind::Fill { text } => Some(format!("“{text}”")),
            Kind::FillSecret { name } => Some(format!("${{secrets.{name}}}")),
            Kind::Scroll { direction } | Kind::Swipe { direction } => {
                Some(direction.as_str().to_owned())
            }
            Kind::HandleAlert { response } => Some(match response {
                AlertResponse::Accept => "accept".to_owned(),
                AlertResponse::Dismiss => "dismiss".to_owned(),
                AlertResponse::Tap { button } => format!("tap “{button}”"),
            }),
            Kind::WaitFor { state, text, .. } => {
                let state = match state {
                    WaitState::Visible => "visible",
                    WaitState::Gone => "gone",
                };
                Some(
                    text.as_ref()
                        .map_or_else(|| state.to_owned(), |text| format!("{state} “{text}”")),
                )
            }
            Kind::Relaunch { clear_state } => clear_state.then(|| "clear state".to_owned()),
            Kind::Tap | Kind::LongPress | Kind::Back | Kind::HideKeyboard => None,
        };
        let (outcome, message) = match action.outcome() {
            Outcome::Changed => (TraceOutcome::Changed, None),
            Outcome::Unchanged => (TraceOutcome::Unchanged, None),
            Outcome::TimedOut => (TraceOutcome::TimedOut, None),
            Outcome::Failed { message } => (TraceOutcome::Failed, Some(message.clone())),
        };
        Self {
            tool: action.kind().tool().to_owned(),
            target: action.target().map(|target| shown(&target.fingerprint)),
            detail,
            outcome,
            message,
        }
    }
}

/// `#home.next`, else `button “Continue”`, else the role.
fn shown(fingerprint: &ElementFingerprint) -> String {
    if let Some(identifier) = &fingerprint.identifier {
        return format!("#{identifier}");
    }
    let role = serde_json::to_value(fingerprint.role)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default();
    match fingerprint.label.as_ref().or(fingerprint.text.as_ref()) {
        Some(words) => format!("{role} “{words}”"),
        None => role,
    }
}

impl From<State> for AuthoringState {
    fn from(state: State) -> Self {
        match state {
            State::Planning => Self::Planning,
            State::AwaitingPlanReview => Self::AwaitingPlanReview,
            State::Preparing => Self::Preparing,
            State::Exploring => Self::Exploring,
            State::NeedsInput => Self::NeedsInput,
            State::AwaitingReview => Self::AwaitingReview,
            State::Synthesizing => Self::Synthesizing,
            State::Verifying => Self::Verifying,
            State::AwaitingSave => Self::AwaitingSave,
            State::Done => Self::Done,
            State::Failed => Self::Failed,
            State::Cancelled => Self::Cancelled,
        }
    }
}

impl SessionEvent {
    /// What an `AuthoringEvent` is in the log; `None` for those the pipeline logs itself with
    /// more (a verification's result) or that a state change already says.
    pub(crate) fn authoring(
        event: &AuthoringEvent,
        flow_id: &FlowId,
        project_id: &ProjectId,
        environment: Option<&String>,
    ) -> Option<Self> {
        Some(match event {
            AuthoringEvent::Started { intent } => SessionEvent::AuthoringStarted {
                project_id: project_id.clone(),
                intent: intent.clone(),
                flow_id: flow_id.clone(),
                environment: environment.cloned(),
            },
            AuthoringEvent::StateChanged(state) => SessionEvent::AuthoringStateChanged {
                state: AuthoringState::from(*state),
                error: None,
            },
            AuthoringEvent::PlanProposed(plan) => SessionEvent::PlanProposed {
                plan: PlanRecord::from(plan),
            },
            AuthoringEvent::PlanEdited(plan) => SessionEvent::PlanEdited {
                plan: PlanRecord::from(plan),
            },
            AuthoringEvent::PlanRevisionRequested { feedback } => {
                SessionEvent::PlanRevisionRequested {
                    feedback: feedback.clone(),
                }
            }
            AuthoringEvent::PlanApproved(plan) => SessionEvent::PlanApproved {
                plan: PlanRecord::from(plan),
            },
            AuthoringEvent::ExplorationFinished(report) => SessionEvent::ExplorationFinished {
                summary: report.summary.clone(),
                assertions: report.proposed_assertions.clone(),
            },
            AuthoringEvent::RecordingRejected { feedback } => SessionEvent::RecordingRejected {
                feedback: feedback.clone(),
            },
            AuthoringEvent::RecordingApproved => SessionEvent::RecordingApproved {},
            AuthoringEvent::DraftSynthesized { flow, attempt } => SessionEvent::DraftSynthesized {
                attempt: i64::try_from(*attempt).unwrap_or(i64::MAX),
                flow: FlowText::from(flow.as_ref()),
            },
            // The pipeline logs these with what only it knows: the labels a question asks to
            // confirm, the verification's result, the saved file's path; `Failed` rides on the
            // state change.
            AuthoringEvent::QuestionAsked(_)
            | AuthoringEvent::QuestionAnswered(_)
            | AuthoringEvent::VerificationPassed
            | AuthoringEvent::VerificationFailed { .. }
            | AuthoringEvent::FlowSaved(_)
            | AuthoringEvent::Failed(_) => return None,
        })
    }

    /// A trace entry as the log shows it; `None` for the notes and the human's words, which the
    /// log has as questions, answers and feedback.
    pub(crate) fn trace(entry: &Entry) -> Option<Self> {
        Some(match entry {
            Entry::Action(action) => SessionEvent::TraceAction {
                action: TraceAction::from(action),
            },
            Entry::StepBoundary {
                intent, assertions, ..
            } => SessionEvent::TraceStepMarked {
                intent: intent.clone(),
                assertions: assertions
                    .iter()
                    .map(|assertion| assertion.intent.clone())
                    .collect(),
            },
            Entry::Finish(finish) => SessionEvent::TraceFinished {
                summary: finish.summary.clone(),
                assertions: finish
                    .assertions
                    .iter()
                    .map(|assertion| assertion.intent.clone())
                    .collect(),
            },
            Entry::Note { .. } | Entry::User { .. } => return None,
        })
    }
}
