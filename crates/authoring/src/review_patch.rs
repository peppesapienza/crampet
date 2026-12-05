//! What the Synthesiser pass may change on a draft.

use std::collections::HashSet;
use std::fmt;

use crampet_flows::{Action, Flow, FlowPatch, Kind, Step, StepId, WaitState};
use crampet_primitives::{CrampetError, Keyword};

/// A patch the Synthesiser pass may make on a draft: one that `new` checks against the draft it
/// patches. It polishes how the flow reads, prunes the recording's detours and adds checks, never
/// removes or loosens one (boundary 6).
///
/// - Steps that are `locked` stay exactly as they are; assertion steps keep everything but their
///   `intent`, so an assertion can't be dropped, retargeted or loosened.
/// - Every other step keeps its id, order, action kind and what it does (the text it types, the
///   way it scrolls or waits, the flow it runs). Its `intent` and `optional` flag may change, and
///   its target may promote or drop one of its own fallbacks, never take a selector it didn't
///   have: the review can't see the screen.
/// - A note may be added where there's none, but never changed: the Synthesizer's notes are
///   warnings for the person (a weak selector, a text that isn't checked).
/// - A tap, typing, a scroll or hiding the keyboard may be removed, to prune a detour the
///   Operator took (a wrong tab, then back). Nothing else is: a reused flow is the approved
///   plan's, and a launch, an alert's answer or a wait shape what the next steps meet.
/// - Before a check that passes when something is gone (`assertNotVisible`, a `waitFor` absent),
///   no action may be removed or made optional: the check would pass because the action no
///   longer ran, not because the app works.
/// - New steps may be added only as assertions, with new ids, never locked: a review can't invent
///   actions the recording didn't do.
/// - Of the flow's own fields, only `name` and `intent` may change.
///
/// Unlike a heal, a review may change nothing: an empty patch is a draft that reads well already.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewPatch {
    pub patch: FlowPatch,
    pub draft: Flow,
    pub reviewed: Flow,
}

impl ReviewPatch {
    pub fn new(patch: FlowPatch, draft: &Flow) -> Result<Self, Violation> {
        // Already a `FLOW_INVALID` `CrampetError`, which Swift's `wrapping` keeps as it is.
        let reviewed = patch.applied(draft).map_err(Violation::DoesNotApply)?;
        let renamed = draft
            .replacing(
                reviewed.name.clone(),
                reviewed.intent.clone(),
                reviewed.steps.clone(),
            )
            .ok();
        if renamed.as_ref() != Some(&reviewed) {
            return Err(Violation::ChangesFlow(
                draft
                    .first_difference(&reviewed, &["name", "intent"])
                    .to_owned(),
            ));
        }

        let mut kept = Vec::new();
        for step in &draft.steps {
            let Some(polished) = reviewed.step(step.id.as_str()) else {
                if !is_prunable(step) {
                    return Err(Violation::RemovesStep(step.id.clone()));
                }
                continue;
            };
            if is_prunable(step) && polished.action.kind() != step.action.kind() {
                return Err(Violation::ReusesId(step.id.clone()));
            }
            check(step, polished)?;
            kept.push(&step.id);
        }
        let draft_ids: HashSet<&StepId> = draft.steps.iter().map(|step| &step.id).collect();
        let reviewed_kept: Vec<&StepId> = reviewed
            .steps
            .iter()
            .map(|step| &step.id)
            .filter(|id| draft_ids.contains(id))
            .collect();
        if reviewed_kept != kept {
            return Err(Violation::ReordersSteps);
        }
        for step in reviewed
            .steps
            .iter()
            .filter(|step| !draft_ids.contains(&step.id))
        {
            if !step.action.is_assertion() {
                return Err(Violation::AddsAction(
                    step.id.clone(),
                    step.action.kind().as_str().to_owned(),
                ));
            }
            if step.is_locked {
                return Err(Violation::AddsLockedStep(step.id.clone()));
            }
        }
        check_negative_checks(draft, &reviewed)?;

        Ok(Self {
            patch,
            draft: draft.clone(),
            reviewed,
        })
    }
}

/// Why a patch isn't one a review may make. Its `Display` names the step and the field.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Violation {
    DoesNotApply(CrampetError),
    /// The flow's own fields, by their key in a flow file (`preconditions`).
    ChangesFlow(String),
    ChangesLockedStep(StepId),
    /// What it changes, by its key in a flow file (`assertText`, `timeoutMs`).
    ChangesAssertion(StepId, String),
    ChangesStep(StepId, String),
    /// A selector the step didn't have, as its selector or a fallback.
    AddsSelector(StepId),
    ChangesNote(StepId),
    /// A step a review can't remove: locked, or not a tap, typing, scroll or hiding the keyboard.
    RemovesStep(StepId),
    /// A new step with the id of a step it removes.
    ReusesId(StepId),
    /// An action removed or made optional before a check that passes when something is gone,
    /// which would then pass for the wrong reason.
    WeakensNegativeCheck {
        step: StepId,
        check: StepId,
    },
    ReordersSteps,
    /// A new step that isn't an assertion, by its action's key.
    AddsAction(StepId, String),
    AddsLockedStep(StepId),
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DoesNotApply(error) => f.write_str(&error.message),
            Self::ChangesFlow(field) => write!(
                f,
                "The patch changes the flow's `{field}`: a review changes only its name, intent \
                 and steps"
            ),
            Self::ChangesLockedStep(id) => {
                write!(f, "Step `{id}` is locked: only a person changes it")
            }
            Self::ChangesAssertion(id, what) => write!(
                f,
                "The patch changes assertion `{id}`'s `{what}`: a review may reword an assertion \
                 but never drop, retarget or loosen it; add a new one instead"
            ),
            Self::ChangesStep(id, what) => write!(
                f,
                "The patch changes step `{id}`'s `{what}`: a review changes a step's intent, \
                 `optional` and selectors, not what it does"
            ),
            Self::AddsSelector(id) => write!(
                f,
                "The patch gives step `{id}` a selector it didn't have: a review may only promote \
                 or drop one of the step's own fallbacks, since it can't see the screen"
            ),
            Self::ChangesNote(id) => write!(
                f,
                "The patch changes step `{id}`'s note: a review may add a note where there's \
                 none, but the draft's notes are warnings for the person and stay"
            ),
            Self::RemovesStep(id) => write!(
                f,
                "The patch removes step `{id}`: a review removes only an unlocked tap, typing, \
                 scroll or hiding the keyboard, never a check, a wait, a launch, an alert's \
                 answer or a reused flow"
            ),
            Self::ReusesId(id) => write!(
                f,
                "The patch gives a new step the id `{id}` of a step it removes: new steps need \
                 new ids"
            ),
            Self::WeakensNegativeCheck { step, check } => write!(
                f,
                "The patch removes step `{step}` or makes it optional before `{check}`, which \
                 checks that something is gone: it would pass because the action didn't run"
            ),
            Self::ReordersSteps => {
                f.write_str("The patch reorders steps: a review keeps the recording's order")
            }
            Self::AddsAction(id, action) => write!(
                f,
                "The patch adds step `{id}`, a `{action}`: a review may add only assertions, not \
                 actions the recording didn't do"
            ),
            Self::AddsLockedStep(id) => write!(
                f,
                "The patch adds step `{id}` locked: only a person locks a step"
            ),
        }
    }
}

impl std::error::Error for Violation {}

/// A review may prune it: an unlocked detour the Operator may have taken. The match is
/// exhaustive, so a new action kind needs a decision here.
fn is_prunable(step: &Step) -> bool {
    if step.is_locked {
        return false;
    }
    match step.action.kind() {
        Kind::TapOn | Kind::InputText | Kind::ScrollUntilVisible | Kind::HideKeyboard => true,
        Kind::LaunchApp
        | Kind::WaitFor
        | Kind::AssertVisible
        | Kind::AssertNotVisible
        | Kind::AssertText
        | Kind::HandleAlert
        | Kind::RunFlow => false,
    }
}

/// Passes when an element is gone, so it passes too when the action that would have shown the
/// element didn't run.
fn passes_when_absent(step: &Step) -> bool {
    match &step.action {
        Action::AssertNotVisible(_) => true,
        Action::WaitFor(wait) => wait.state == WaitState::Absent,
        _ => false,
    }
}

/// Fails unless `polished`, the step with the same id in the reviewed flow, changes only what a
/// review may.
fn check(step: &Step, polished: &Step) -> Result<(), Violation> {
    if step.is_locked {
        if polished != step {
            return Err(Violation::ChangesLockedStep(step.id.clone()));
        }
        return Ok(());
    }
    if let Some(note) = &step.note
        && polished.note.as_ref() != Some(note)
    {
        return Err(Violation::ChangesNote(step.id.clone()));
    }
    // An assertion keeps its action and `optional` flag; an action takes the polished ones, then
    // must do the same. Comparing whole steps refuses a field added to `Step` later too.
    let keeps_action = step.action.is_assertion();
    let expected = step
        .replacing(
            polished.intent.clone(),
            if keeps_action {
                step.action.clone()
            } else {
                polished.action.clone()
            },
            if keeps_action {
                step.is_optional
            } else {
                polished.is_optional
            },
            polished.note.clone(),
        )
        .ok();
    if expected.as_ref() != Some(polished) {
        let field = step
            .first_difference(polished, &["intent", "note"])
            .to_owned();
        return Err(if keeps_action {
            Violation::ChangesAssertion(step.id.clone(), field)
        } else {
            Violation::ChangesStep(step.id.clone(), field)
        });
    }
    if !keeps_action
        && polished
            .action
            .replacing_target(step.action.target().cloned())
            != step.action
    {
        return Err(Violation::ChangesStep(
            step.id.clone(),
            step.action.kind().as_str().to_owned(),
        ));
    }
    if !targets_within(&polished.action, &step.action) {
        return Err(Violation::AddsSelector(step.id.clone()));
    }
    Ok(())
}

/// Whether `action`'s target's selectors are all ones `draft`'s target already had.
fn targets_within(action: &Action, draft: &Action) -> bool {
    let (Some(target), Some(draft_target)) = (action.target(), draft.target()) else {
        return true;
    };
    let had: Vec<_> = std::iter::once(&draft_target.selector)
        .chain(&draft_target.fallbacks)
        .collect();
    std::iter::once(&target.selector)
        .chain(&target.fallbacks)
        .all(|selector| had.contains(&selector))
}

/// Fails unless every action of `draft` before `reviewed`'s last check that passes when something
/// is gone still runs there, and isn't newly optional.
fn check_negative_checks(draft: &Flow, reviewed: &Flow) -> Result<(), Violation> {
    let Some(last) = reviewed.steps.iter().rposition(passes_when_absent) else {
        return Ok(());
    };
    let check = &reviewed.steps[last].id;
    let after: HashSet<&StepId> = reviewed.steps[last + 1..]
        .iter()
        .map(|step| &step.id)
        .collect();
    // A removed step ran after the check only if a draft step before it still runs after it;
    // where the draft can't tell, it counts as before.
    let first_after = draft
        .steps
        .iter()
        .position(|step| after.contains(&step.id))
        .unwrap_or(draft.steps.len());
    for (index, step) in draft.steps.iter().enumerate() {
        if after.contains(&step.id) {
            continue;
        }
        let weakened = match reviewed.step(step.id.as_str()) {
            Some(polished) => polished.is_optional && !step.is_optional,
            None => index <= first_after,
        };
        if weakened {
            return Err(Violation::WeakensNegativeCheck {
                step: step.id.clone(),
                check: check.clone(),
            });
        }
    }
    Ok(())
}
