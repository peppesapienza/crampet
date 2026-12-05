//! The assertion-coverage lint (O9).

use std::fmt;

use crate::flow::Flow;
use crate::step::{Action, StepId};

/// Where a flow asserts too little for a run to show its actions did what they're for (O9): a heal
/// could rebind such a tap to another element and the flow would still pass.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CoverageWarning {
    /// Nothing is asserted after this step, the flow's last action.
    NothingAssertedAfter(StepId),
    /// These acting steps, more than `MAX_UNASSERTED_ACTIONS`, have no assertion between them.
    UnassertedRun(Vec<StepId>),
}

impl fmt::Display for CoverageWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NothingAssertedAfter(step) => write!(
                f,
                "Nothing is asserted after `{step}`, the last action: the flow passes whatever it did"
            ),
            Self::UnassertedRun(steps) => {
                let name = |step: Option<&StepId>| step.map_or("", StepId::as_str).to_owned();
                write!(
                    f,
                    "`{}` to `{}` are {} actions with no assertion between them (more than {})",
                    name(steps.first()),
                    name(steps.last()),
                    steps.len(),
                    Flow::MAX_UNASSERTED_ACTIONS
                )
            }
        }
    }
}

enum Coverage {
    Acts,
    Checks,
    Neither,
}

impl Action {
    /// What a step counts as for `coverage_warnings` (O9). A `runFlow` checks: the called flow is
    /// checked on its own. Scrolling, waiting and hiding the keyboard move nothing along.
    fn coverage(&self) -> Coverage {
        match self {
            Action::LaunchApp(_)
            | Action::TapOn(_)
            | Action::InputText(_)
            | Action::HandleAlert(_) => Coverage::Acts,
            Action::AssertVisible(_)
            | Action::AssertNotVisible(_)
            | Action::AssertText(_)
            | Action::RunFlow(_) => Coverage::Checks,
            Action::HideKeyboard | Action::ScrollUntilVisible(_) | Action::WaitFor(_) => {
                Coverage::Neither
            }
        }
    }
}

impl Flow {
    /// More acting steps than this in a row, with no assertion between them, is a long run (O9).
    pub const MAX_UNASSERTED_ACTIONS: usize = 5;

    /// Deterministic, so synthesis and the flow-set checks warn alike (O9): the long runs in step
    /// order, then the end.
    pub fn coverage_warnings(&self) -> Vec<CoverageWarning> {
        let mut warnings = Vec::new();
        let mut run: Vec<StepId> = Vec::new();
        for step in &self.steps {
            match step.action.coverage() {
                Coverage::Acts => run.push(step.id.clone()),
                Coverage::Checks => {
                    if run.len() > Self::MAX_UNASSERTED_ACTIONS {
                        warnings.push(CoverageWarning::UnassertedRun(run.clone()));
                    }
                    run.clear();
                }
                Coverage::Neither => {}
            }
        }
        if run.len() > Self::MAX_UNASSERTED_ACTIONS {
            warnings.push(CoverageWarning::UnassertedRun(run.clone()));
        }
        if let Some(last) = run.pop() {
            warnings.push(CoverageWarning::NothingAssertedAfter(last));
        }
        warnings
    }
}
