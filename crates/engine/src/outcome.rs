//! `RunOutcome.swift`.

use crampet_execution::RunResultStatus;

use crate::session_event::{FlowRecord, SessionState};

/// How a run session ended, from its events: the verdict `crampet run`'s exit code and the app
/// show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunOutcome {
    /// Every flow it ran passed; skipped flows don't count (D41).
    Passed,
    /// A flow found the app not as it expects.
    Failed,
    /// The run or a flow couldn't go on (a build, the device, the driver), or the session didn't
    /// end (its process died: `abandoned`).
    Error,
    Cancelled,
}

impl RunOutcome {
    /// `cancelled` wins, as someone stopped it; then `failed`, which an error in a later flow
    /// mustn't hide; then `error`.
    pub fn new(state: Option<SessionState>, results: &[FlowRecord]) -> Self {
        let has = |status| results.iter().any(|result| result.status == status);
        if state == Some(SessionState::Cancelled) {
            RunOutcome::Cancelled
        } else if has(RunResultStatus::Failed) {
            RunOutcome::Failed
        } else if state != Some(SessionState::Completed) || has(RunResultStatus::Error) {
            RunOutcome::Error
        } else {
            RunOutcome::Passed
        }
    }
}
