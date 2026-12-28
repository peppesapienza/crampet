//! Grouping a run's failures: one heal session per cause (ADR-0021).

use crampet_execution::{RunResult, RunResultStatus};
use crampet_flows::StepId;
use crampet_primitives::FlowId;

use crate::rules::failing_step;

/// The failures of a run that stopped at the same step of the same flow file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cause {
    /// The flow that owns the step, which may be one the failed flows call.
    pub flow_id: FlowId,
    pub step: StepId,
    /// The first flow that failed there: the one a session reproduces and verifies.
    pub failed_flow: FlowId,
    pub also_failing: Vec<FlowId>,
}

/// What a run's results leave to heal, in the order the flows ran: a cause per failing step of
/// the `failed` results. An `error` result says nothing about the app and needs no session. A
/// failure the rules class (a crash) is a cause like any other: its session ends at once.
pub fn causes<'a>(results: impl IntoIterator<Item = &'a RunResult>) -> Vec<Cause> {
    let mut causes: Vec<Cause> = Vec::new();
    for result in results {
        if result.status != RunResultStatus::Failed {
            continue;
        }
        let Some((flow_id, step)) = result.divergence.as_ref().and_then(failing_step) else {
            continue;
        };
        let known = causes
            .iter_mut()
            .find(|cause| cause.flow_id == *flow_id && cause.step == *step);
        match known {
            Some(cause) => cause.also_failing.push(result.flow_id.clone()),
            None => causes.push(Cause {
                flow_id: flow_id.clone(),
                step: step.clone(),
                failed_flow: result.flow_id.clone(),
                also_failing: Vec::new(),
            }),
        }
    }
    causes
}
