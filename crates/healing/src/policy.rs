//! The heal policy of `mode: auto` (docs/07-healing.md, Heal policy).

use std::collections::BTreeSet;

use crate::heal_patch::Change;
use crate::proposal::HealProposal;

/// Which proposals may be applied without a person. Engine makes it from `crampet.yaml`'s
/// `healing.autoApply`, and asks only about a pending proposal in `mode: auto`.
#[derive(Debug, Clone, PartialEq)]
pub struct HealPolicy {
    /// The most patch operations a proposal may have, over all its repairs.
    pub max_operations: usize,
    pub allowed_changes: BTreeSet<Change>,
    /// The least triage confidence, from 0 to 1.
    pub min_confidence: f64,
}

impl HealPolicy {
    pub fn allows(&self, proposal: &HealProposal) -> bool {
        let operations: usize = proposal
            .repairs
            .iter()
            .map(|repair| repair.patch.patch.operations.len())
            .sum();
        operations <= self.max_operations
            && proposal
                .repairs
                .iter()
                .all(|repair| repair.patch.changes.is_subset(&self.allowed_changes))
            && proposal
                .triage
                .as_ref()
                .is_none_or(|triage| triage.confidence() >= self.min_confidence)
    }
}
