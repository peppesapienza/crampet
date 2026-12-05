//! What an authoring session's transitions record.

use crampet_flows::Flow;
use crampet_primitives::{CrampetError, FlowId};

use crate::explorer::ExplorationReport;
use crate::plan::Plan;
use crate::session::State;

/// What an authoring session's transitions record, in order; a state change comes after the
/// facts that caused it. Engine writes them to the session's event log in its own types (#34).
#[derive(Debug, Clone, PartialEq)]
pub enum AuthoringEvent {
    Started {
        intent: String,
    },
    StateChanged(State),
    PlanProposed(Plan),
    PlanEdited(Plan),
    PlanRevisionRequested {
        feedback: String,
    },
    PlanApproved(Plan),
    QuestionAsked(String),
    QuestionAnswered(String),
    ExplorationFinished(ExplorationReport),
    RecordingRejected {
        feedback: String,
    },
    RecordingApproved,
    /// `attempt` counts from 1.
    DraftSynthesized {
        flow: Box<Flow>,
        attempt: usize,
    },
    VerificationPassed,
    VerificationFailed {
        error: CrampetError,
        attempt: usize,
    },
    FlowSaved(FlowId),
    Failed(CrampetError),
}
