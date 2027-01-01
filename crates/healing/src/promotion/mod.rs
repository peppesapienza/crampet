//! Promoting a fallback that passed: the repair that needs no agent (docs/07-healing.md, Selector
//! drift as an early warning).

use crampet_flows::{Flow, FlowPatch, Operation, StepId};

use crate::heal_patch::HealPatch;
use crate::repair::Repair;

/// The repair that makes each drifted step's fallback its selector; the old selector stays, as its
/// last fallback. `drifted` names each step with the fallback that passed. A step a heal can't
/// change (locked) is left out, and so is one past the size a patch may have, which drifts again
/// in the next run. `None` when no step is left.
pub fn promotion(flow: &Flow, drifted: &[(StepId, usize)]) -> Option<Repair> {
    let check = |operations: Vec<Operation>| {
        HealPatch::new(
            FlowPatch::new(operations),
            flow,
            HealPatch::DEFAULT_MAX_OPERATIONS,
        )
        .ok()
    };
    let (steps, operations): (Vec<&StepId>, Vec<Operation>) = drifted
        .iter()
        .filter_map(|(step, fallback)| {
            let operation = Operation::promoting(flow, step, *fallback)?;
            check(vec![operation.clone()]).map(|_| (step, operation))
        })
        .take(HealPatch::DEFAULT_MAX_OPERATIONS)
        .unzip();
    let patch = check(operations)?;
    let steps: Vec<String> = steps.iter().map(|step| format!("`{step}`")).collect();
    Some(Repair {
        patch,
        reason: format!(
            "Passed with a fallback selector, which is now the selector of {}",
            steps.join(", ")
        ),
    })
}

#[cfg(test)]
mod tests;
