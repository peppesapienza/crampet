//! The patch invariants of docs/07-healing.md (Pipeline step 5).

use std::collections::{BTreeSet, HashSet};
use std::fmt;

use crampet_flows::{Action, Flow, FlowPatch, Step, StepId, Target};
use crampet_primitives::{CrampetError, Keyword};

/// A patch a heal may propose: one that passes the patch invariants of docs/07-healing.md
/// (Pipeline step 5), which `new` checks against the flow it patches. It repairs *how* steps are
/// done, never *what* they check (boundary 6).
///
/// - Steps that are `locked` or assertions stay exactly as they are, so the assertion count
///   can't fall.
/// - Every other step keeps its id, order, intent, action and options. Only its selector,
///   fallbacks and scrolling may change.
/// - New steps may be added, but not locked ones. The flow's own fields don't change.
/// - At most `max_operations` operations (default 5). A larger patch means the journey changed.
#[derive(Debug, Clone, PartialEq)]
pub struct HealPatch {
    pub patch: FlowPatch,
    pub base: Flow,
    pub patched: Flow,
    /// What it changes, for the heal policy's `allowedOps`.
    pub changes: BTreeSet<Change>,
}

impl HealPatch {
    pub const DEFAULT_MAX_OPERATIONS: usize = 5;

    pub fn new(patch: FlowPatch, base: &Flow, max_operations: usize) -> Result<Self, Violation> {
        if patch.operations.len() > max_operations {
            return Err(Violation::TooLarge {
                operations: patch.operations.len(),
                limit: max_operations,
            });
        }
        // Already a `FLOW_INVALID` `CrampetError`, which Swift's `wrapping` keeps as it is.
        let patched = patch.applied(base).map_err(Violation::DoesNotApply)?;
        if patched == *base {
            return Err(Violation::ChangesNothing);
        }
        if base.replacing_steps(patched.steps.clone()).ok().as_ref() != Some(&patched) {
            return Err(Violation::ChangesFlow(
                base.first_difference(&patched, &[]).to_owned(),
            ));
        }

        let mut changes = BTreeSet::new();
        for step in &base.steps {
            let healed = patched.step(step.id.as_str());
            if is_protected(step) {
                if healed != Some(step) {
                    return Err(Violation::ChangesProtectedStep(step.id.clone()));
                }
                continue;
            }
            let Some(healed) = healed else {
                return Err(Violation::RemovesStep(step.id.clone()));
            };
            changes.extend(step_changes(step, healed)?);
        }
        let base_ids: HashSet<&StepId> = base.steps.iter().map(|step| &step.id).collect();
        let kept: Vec<&StepId> = patched
            .steps
            .iter()
            .map(|step| &step.id)
            .filter(|id| base_ids.contains(id))
            .collect();
        if !kept
            .iter()
            .copied()
            .eq(base.steps.iter().map(|step| &step.id))
        {
            return Err(Violation::ReordersSteps);
        }
        for step in patched
            .steps
            .iter()
            .filter(|step| !base_ids.contains(&step.id))
        {
            if step.is_locked {
                return Err(Violation::AddsLockedStep(step.id.clone()));
            }
            changes.insert(Change::inserted(step));
        }

        Ok(Self {
            patch,
            base: base.clone(),
            patched,
            changes,
        })
    }
}

/// The kinds of change Pipeline step 5 allows, as the heal policy's `allowedOps` names them.
/// `override` comes with per-platform selector overrides (#71). Ordered as Swift declares them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Change {
    /// A step's main selector.
    Selector,
    Fallback,
    /// A new `waitFor` step.
    WaitFor,
    /// A new `optional` step, e.g. dismissing a sheet that may show.
    OptionalStep,
    /// New steps that reach the same intent, e.g. through a new intermediate screen.
    InsertSteps,
    /// A `scrollUntilVisible` step's direction or count.
    Scroll,
}

impl Change {
    pub const ALL: [Change; 6] = [
        Change::Selector,
        Change::Fallback,
        Change::WaitFor,
        Change::OptionalStep,
        Change::InsertSteps,
        Change::Scroll,
    ];

    /// Swift's raw value, as the heal policy's `allowedOps` spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Change::Selector => "selector",
            Change::Fallback => "fallback",
            Change::WaitFor => "waitFor",
            Change::OptionalStep => "optionalStep",
            Change::InsertSteps => "insertSteps",
            Change::Scroll => "scroll",
        }
    }

    fn inserted(step: &Step) -> Self {
        if matches!(step.action, Action::WaitFor(_)) {
            Change::WaitFor
        } else if step.is_optional {
            Change::OptionalStep
        } else {
            Change::InsertSteps
        }
    }
}

/// Why a patch isn't one a heal may propose. The Healer gets its `Display` back as
/// `propose_patch`'s error, and the heal ends as `NeedsHuman` if it can't do better.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Violation {
    ChangesNothing,
    /// The journey changed: more than a heal should repair.
    TooLarge {
        operations: usize,
        limit: usize,
    },
    DoesNotApply(CrampetError),
    /// The flow's own fields, by their key in a flow file (`intent`, `preconditions`).
    ChangesFlow(String),
    ChangesProtectedStep(StepId),
    RemovesStep(StepId),
    ReordersSteps,
    /// What it changes, by its key in a flow file (`intent`, `tapOn`).
    ChangesStep(StepId, String),
    AddsLockedStep(StepId),
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChangesNothing => f.write_str("The patch changes nothing"),
            Self::TooLarge { operations, limit } => write!(
                f,
                "The patch has {operations} operations and a heal has at most {limit}: the \
                 journey looks changed, so a person should look at it"
            ),
            Self::DoesNotApply(error) => f.write_str(&error.message),
            Self::ChangesFlow(field) => write!(
                f,
                "The patch changes the flow's `{field}`: a heal changes only steps"
            ),
            Self::ChangesProtectedStep(id) => write!(
                f,
                "Step `{id}` is locked or an assertion: a heal can't change or remove it, since \
                 that could hide a regression"
            ),
            Self::RemovesStep(id) => write!(
                f,
                "The patch removes step `{id}`: a heal keeps every step and changes how it's done"
            ),
            Self::ReordersSteps => f.write_str(
                "The patch reorders steps: a heal keeps their order and may only insert new ones",
            ),
            Self::ChangesStep(id, what) => write!(
                f,
                "The patch changes step `{id}`'s `{what}`: a heal changes only a step's \
                 selector, fallbacks and scrolling"
            ),
            Self::AddsLockedStep(id) => write!(
                f,
                "The patch adds step `{id}` locked: only a person locks a step"
            ),
        }
    }
}

impl std::error::Error for Violation {}

/// Heals may not change or remove it (boundary 6).
fn is_protected(step: &Step) -> bool {
    step.is_locked || step.action.is_assertion()
}

/// What a heal changes between `step` and `healed`, the step with the same id in the patched
/// flow.
fn step_changes(step: &Step, healed: &Step) -> Result<BTreeSet<Change>, Violation> {
    if step.replacing_action(healed.action.clone()).ok().as_ref() != Some(healed) {
        return Err(Violation::ChangesStep(
            step.id.clone(),
            step.first_difference(healed, &[]).to_owned(),
        ));
    }
    action_changes(&step.action, &healed.action).ok_or_else(|| {
        Violation::ChangesStep(step.id.clone(), step.action.kind().as_str().to_owned())
    })
}

/// What changes between `action` and `healed`, or `None` when something other than a selector,
/// the fallbacks or scrolling does.
fn action_changes(action: &Action, healed: &Action) -> Option<BTreeSet<Change>> {
    match (action, healed) {
        (Action::TapOn(target), Action::TapOn(healed_target)) => {
            Some(target_changes(target, healed_target))
        }
        (Action::InputText(input), Action::InputText(healed_input)) => {
            if input.text != healed_input.text || input.mode != healed_input.mode {
                return None;
            }
            match (&input.target, &healed_input.target) {
                (Some(target), Some(healed_target)) => Some(target_changes(target, healed_target)),
                _ => (input == healed_input).then(BTreeSet::new),
            }
        }
        (Action::ScrollUntilVisible(scroll), Action::ScrollUntilVisible(healed_scroll)) => {
            let mut changes = target_changes(&scroll.target, &healed_scroll.target);
            if scroll.direction != healed_scroll.direction
                || scroll.max_scrolls != healed_scroll.max_scrolls
            {
                changes.insert(Change::Scroll);
            }
            Some(changes)
        }
        (Action::WaitFor(wait), Action::WaitFor(healed_wait)) => {
            if wait.state != healed_wait.state {
                return None;
            }
            Some(if wait.selector == healed_wait.selector {
                BTreeSet::new()
            } else {
                BTreeSet::from([Change::Selector])
            })
        }
        _ => (action == healed).then(BTreeSet::new),
    }
}

fn target_changes(target: &Target, healed: &Target) -> BTreeSet<Change> {
    let mut changes = BTreeSet::new();
    if target.selector != healed.selector {
        changes.insert(Change::Selector);
    }
    if target.fallbacks != healed.fallbacks {
        changes.insert(Change::Fallback);
    }
    changes
}
