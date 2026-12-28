//! The checks that need no model (docs/07-healing.md, Pipeline step 2).

use crampet_device::AppState;
use crampet_execution::{Divergence, RunResult, RunResultStatus};
use crampet_flows::StepId;
use crampet_primitives::FlowId;
use crampet_primitives::error::Code;

use crate::triage::FailureClass;

/// The class of a result that needs no triage, for the app `app_id`: `None` when it passed or
/// only running it again, and triage, can tell.
///
/// A crash of the app is a regression wherever the run stopped, and a crash of another process
/// is the environment's. Without a report, an app that stopped running is a regression only when
/// the flow `failed`: after an `error` it may never have started.
pub fn classify(result: &RunResult, app_id: &str) -> Option<FailureClass> {
    if result.status == RunResultStatus::Passed {
        return None;
    }
    let divergence = result.divergence.as_ref();
    if let Some(crash) = divergence.and_then(|divergence| divergence.crash.as_ref()) {
        return Some(if crash.app_id == app_id {
            FailureClass::Regression
        } else {
            FailureClass::Environment
        });
    }
    if result.status == RunResultStatus::Error {
        return Some(FailureClass::Environment);
    }
    divergence
        .is_some_and(|divergence| {
            divergence.app_state == Some(AppState::NotRunning)
                || divergence.error.code == Code::AppNotRunning
        })
        .then_some(FailureClass::Regression)
}

/// The step a run stopped at: the flow that owns it and its id. `None` in preconditions.
pub fn failing_step(divergence: &Divergence) -> Option<(&FlowId, &StepId)> {
    let step = divergence.path.ids.last()?;
    Some((&divergence.flow_id, step))
}

/// What running a failed flow again says, when `classify` doesn't class the new result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reproduction {
    /// It passed with the same app build.
    Flaky,
    /// It passed with another build than the run's.
    Resolved,
    SameFailure,
    /// It failed at another step: the first failure was flaky, and this one goes to triage.
    OtherFailure,
}

pub fn reproduction(first: &Divergence, again: &RunResult, same_build: bool) -> Reproduction {
    match &again.divergence {
        None if same_build => Reproduction::Flaky,
        None => Reproduction::Resolved,
        Some(divergence) if failing_step(divergence) == failing_step(first) => {
            Reproduction::SameFailure
        }
        Some(_) => Reproduction::OtherFailure,
    }
}
