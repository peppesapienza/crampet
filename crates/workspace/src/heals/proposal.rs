//! What a heal's page shows of its proposal and its pictures.

use std::path::PathBuf;

use crampet_engine::{EvidenceFile, HealProposal};
use crampet_execution::{EvidenceFormat, EvidenceKind, EvidenceName, StepPath};
use crampet_flows::FlowDiff;
use crampet_primitives::FlowId;

use super::{HealCause, HealViewState};

/// One flow file's repair. The patch passed the invariants, or it couldn't have been read.
#[derive(Debug, Clone, PartialEq)]
pub struct RepairView {
    pub flow: FlowId,
    pub reason: String,
    /// The kinds of change, as `healing.autoApply.allowedOps` names them.
    pub changes: Vec<&'static str>,
    pub operations: usize,
    pub diff: FlowDiff,
}

impl RepairView {
    pub fn of(proposal: &HealProposal) -> Vec<Self> {
        proposal
            .repairs
            .iter()
            .map(|repair| Self {
                flow: repair.flow_id().clone(),
                reason: repair.reason.clone(),
                changes: repair.patch.changes.iter().map(|c| c.as_str()).collect(),
                operations: repair.patch.patch.operations.len(),
                diff: FlowDiff::of_texts(
                    &repair.patch.base.yaml(),
                    &repair.patch.patched.yaml(),
                    FlowDiff::DEFAULT_CONTEXT,
                ),
            })
            .collect()
    }
}

/// A picture the session's log announced; `file` is `None` once it's gone from the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// The step's path, as `s3` or `s1/s3`; empty where a run stopped.
    pub step: String,
    pub file: Option<PathBuf>,
}

/// The screen where the failed flow stopped, and the screens of the last verification run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pictures {
    pub before: Option<Picture>,
    /// The repaired step's screen.
    pub after: Option<Picture>,
    pub steps: Vec<Picture>,
}

impl Pictures {
    pub fn of(state: &HealViewState, files: &[EvidenceFile]) -> Self {
        let Some(HealCause {
            failed_flow, step, ..
        }) = &state.cause
        else {
            return Self::default();
        };
        let screenshots: Vec<(EvidenceName, Picture)> = state
            .artifacts
            .iter()
            .filter_map(|path| {
                let name = EvidenceName::new(path)?;
                (name.flow_id == *failed_flow && name.format == EvidenceFormat::Screenshot).then(
                    || {
                        let picture = Picture {
                            step: name
                                .step
                                .as_ref()
                                .map_or_else(String::new, StepPath::raw_value),
                            file: files
                                .iter()
                                .find(|f| f.path == *path)
                                .map(|f| f.file.clone()),
                        };
                        (name, picture)
                    },
                )
            })
            .collect();
        let before = screenshots
            .iter()
            .find(|(name, _)| name.attempt == 1 && name.kind == EvidenceKind::Divergence)
            .map(|(_, picture)| picture.clone());
        // The first attempt reproduces; only a later one shows the repaired flow.
        let last = screenshots
            .iter()
            .map(|(name, _)| name.attempt)
            .max()
            .filter(|attempt| *attempt > 1);
        let steps: Vec<Picture> = screenshots
            .into_iter()
            .filter(|(name, _)| Some(name.attempt) == last && name.kind == EvidenceKind::Step)
            .map(|(_, picture)| picture)
            .collect();
        let after = steps
            .iter()
            .find(|picture| picture.step.rsplit('/').next() == Some(step.as_str()))
            .cloned();
        Self {
            before,
            after,
            steps,
        }
    }
}
