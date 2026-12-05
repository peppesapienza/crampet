//! `SessionEvent+Authoring.swift`: the payloads of an authoring session's events, in the log's
//! own types (D46). Turning Authoring's events and the trace into them comes with the authoring
//! pipeline (M6); a run's log and the recorded sessions only need to read and write them.

use crampet_primitives::{FlowId, SecretRedaction};
use serde::{Deserialize, Serialize};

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
