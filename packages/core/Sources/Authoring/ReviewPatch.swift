import CrampetFlows
import CrampetPrimitives

/// A patch the Synthesiser pass may make on a draft: one that `init` checks against the draft it
/// patches. It polishes how the flow reads, prunes the recording's detours and adds checks, never
/// removes or loosens one (boundary 6).
///
/// - Steps that are `locked` stay exactly as they are; assertion steps keep everything but their
///   `intent`, so an assertion can't be dropped, retargeted or loosened.
/// - Every other step keeps its id, order, action kind and what it does (the text it types, the
///   way it scrolls or waits, the flow it runs). Its `intent` and `optional` flag may change, and
///   its target may promote or drop one of its own fallbacks, never take a selector it didn't have:
///   the review can't see the screen.
/// - A note may be added where there's none, but never changed: the Synthesizer's notes are
///   warnings for the person (a weak selector, a text that isn't checked).
/// - A tap, typing, a scroll or hiding the keyboard may be removed, to prune a detour the Operator
///   took (a wrong tab, then back). Nothing else is: a reused flow is the approved plan's, and a
///   launch, an alert's answer or a wait shape what the next steps meet.
/// - Before a check that passes when something is gone (`assertNotVisible`, a `waitFor` absent),
///   no action may be removed or made optional: the check would pass because the action no longer
///   ran, not because the app works.
/// - New steps may be added only as assertions, with new ids, never locked: a review can't invent
///   actions the recording didn't do.
/// - Of the flow's own fields, only `name` and `intent` may change.
///
/// Unlike a heal, a review may change nothing: an empty patch is a draft that reads well already.
public struct ReviewPatch: Hashable, Sendable {
  public let patch: FlowPatch
  public let draft: Flow
  public let reviewed: Flow

  public init(_ patch: FlowPatch, on draft: Flow) throws(Violation) {
    let reviewed: Flow
    do {
      reviewed = try patch.applied(to: draft)
    } catch {
      throw .doesNotApply(CrampetError(wrapping: error, code: .flowInvalid))
    }
    let renamed = try? draft.replacing(
      name: reviewed.name, intent: reviewed.intent, steps: reviewed.steps)
    guard renamed == reviewed else {
      throw .changesFlow(draft.firstDifference(from: reviewed, ignoring: ["name", "intent"]))
    }

    var kept: [Step.ID] = []
    for step in draft.steps {
      guard let polished = reviewed[step: step.id] else {
        guard step.isPrunable else { throw .removesStep(step.id) }
        continue
      }
      if step.isPrunable, polished.action.kind != step.action.kind {
        throw .reusesID(step.id)
      }
      try step.check(polished)
      kept.append(step.id)
    }
    let draftIDs = Set(draft.steps.map(\.id))
    guard reviewed.steps.map(\.id).filter(draftIDs.contains) == kept else {
      throw .reordersSteps
    }
    for step in reviewed.steps where !draftIDs.contains(step.id) {
      guard step.action.isAssertion else { throw .addsAction(step.id, step.action.kind.rawValue) }
      guard !step.isLocked else { throw .addsLockedStep(step.id) }
    }
    try draft.checkNegativeChecks(in: reviewed)

    self.patch = patch
    self.draft = draft
    self.reviewed = reviewed
  }
}

extension ReviewPatch {
  /// Why a patch isn't one a review may make. Its `description` names the step and the field.
  public enum Violation: Error, Hashable, Sendable, CustomStringConvertible {
    case doesNotApply(CrampetError)
    /// The flow's own fields, by their key in a flow file (`preconditions`).
    case changesFlow(String)
    case changesLockedStep(Step.ID)
    /// What it changes, by its key in a flow file (`assertText`, `timeoutMs`).
    case changesAssertion(Step.ID, String)
    case changesStep(Step.ID, String)
    /// A selector the step didn't have, as its selector or a fallback.
    case addsSelector(Step.ID)
    case changesNote(Step.ID)
    /// A step a review can't remove: locked, or not a tap, typing, scroll or hiding the keyboard.
    case removesStep(Step.ID)
    /// A new step with the id of a step it removes.
    case reusesID(Step.ID)
    /// An action removed or made optional before a check that passes when something is gone, which
    /// would then pass for the wrong reason.
    case weakensNegativeCheck(Step.ID, check: Step.ID)
    case reordersSteps
    /// A new step that isn't an assertion, by its action's key.
    case addsAction(Step.ID, String)
    case addsLockedStep(Step.ID)

    public var description: String {
      switch self {
      case .doesNotApply(let error):
        error.message
      case .changesFlow(let field):
        "The patch changes the flow's `\(field)`: a review changes only its name, intent and steps"
      case .changesLockedStep(let id):
        "Step `\(id)` is locked: only a person changes it"
      case .changesAssertion(let id, let what):
        """
        The patch changes assertion `\(id)`'s `\(what)`: a review may reword an assertion but \
        never drop, retarget or loosen it; add a new one instead
        """
      case .changesStep(let id, let what):
        """
        The patch changes step `\(id)`'s `\(what)`: a review changes a step's intent, \
        `optional` and selectors, not what it does
        """
      case .addsSelector(let id):
        """
        The patch gives step `\(id)` a selector it didn't have: a review may only promote or \
        drop one of the step's own fallbacks, since it can't see the screen
        """
      case .changesNote(let id):
        """
        The patch changes step `\(id)`'s note: a review may add a note where there's none, but \
        the draft's notes are warnings for the person and stay
        """
      case .removesStep(let id):
        """
        The patch removes step `\(id)`: a review removes only an unlocked tap, typing, scroll \
        or hiding the keyboard, never a check, a wait, a launch, an alert's answer or a reused flow
        """
      case .reusesID(let id):
        "The patch gives a new step the id `\(id)` of a step it removes: new steps need new ids"
      case .weakensNegativeCheck(let id, let check):
        """
        The patch removes step `\(id)` or makes it optional before `\(check)`, which checks \
        that something is gone: it would pass because the action didn't run
        """
      case .reordersSteps:
        "The patch reorders steps: a review keeps the recording's order"
      case .addsAction(let id, let action):
        """
        The patch adds step `\(id)`, a `\(action)`: a review may add only assertions, not \
        actions the recording didn't do
        """
      case .addsLockedStep(let id):
        "The patch adds step `\(id)` locked: only a person locks a step"
      }
    }
  }
}

extension Step {
  /// A review may prune it: an unlocked detour the Operator may have taken. The switch is
  /// exhaustive, so a new action kind needs a decision here.
  fileprivate var isPrunable: Bool {
    guard !isLocked else { return false }
    switch action.kind {
    case .tapOn, .inputText, .scrollUntilVisible, .hideKeyboard: return true
    case .launchApp, .waitFor, .assertVisible, .assertNotVisible, .assertText, .handleAlert,
      .runFlow:
      return false
    }
  }

  /// Passes when an element is gone, so it passes too when the action that would have shown the
  /// element didn't run.
  fileprivate var passesWhenAbsent: Bool {
    switch action {
    case .assertNotVisible: true
    case .waitFor(let wait): wait.state == .absent
    default: false
    }
  }

  /// Throws unless `polished`, the step with the same id in the reviewed flow, changes only what a
  /// review may.
  fileprivate func check(_ polished: Step) throws(ReviewPatch.Violation) {
    if isLocked {
      guard polished == self else { throw .changesLockedStep(id) }
      return
    }
    if let note, polished.note != note { throw .changesNote(id) }
    // An assertion keeps its action and `optional` flag; an action takes the polished ones, then
    // must do the same. Comparing whole steps refuses a field added to `Step` later too.
    let keepsAction = action.isAssertion
    let expected = try? replacing(
      intent: polished.intent, action: keepsAction ? action : polished.action,
      isOptional: keepsAction ? isOptional : polished.isOptional, note: polished.note)
    guard expected == polished else {
      let field = firstDifference(from: polished, ignoring: ["intent", "note"])
      throw keepsAction ? .changesAssertion(id, field) : .changesStep(id, field)
    }
    guard keepsAction || polished.action.replacingTarget(action.target) == action else {
      throw .changesStep(id, action.kind.rawValue)
    }
    guard polished.action.targets(within: action) else { throw .addsSelector(id) }
  }
}

extension Step.Action {
  /// Whether its target's selectors are all ones `draft`'s target already had.
  fileprivate func targets(within draft: Self) -> Bool {
    guard let target, let draftTarget = draft.target else { return true }
    return Set([target.selector] + target.fallbacks)
      .isSubset(of: [draftTarget.selector] + draftTarget.fallbacks)
  }
}

extension Flow {
  /// Throws unless every action of this draft before `reviewed`'s last check that passes when
  /// something is gone still runs there, and isn't newly optional.
  fileprivate func checkNegativeChecks(in reviewed: Flow) throws(ReviewPatch.Violation) {
    guard let last = reviewed.steps.lastIndex(where: \.passesWhenAbsent) else { return }
    let check = reviewed.steps[last].id
    let after = Set(reviewed.steps[(last + 1)...].map(\.id))
    // A removed step ran after the check only if a draft step before it still runs after it;
    // where the draft can't tell, it counts as before.
    let firstAfter = steps.firstIndex { after.contains($0.id) } ?? steps.endIndex
    for (index, step) in steps.enumerated() where !after.contains(step.id) {
      if let polished = reviewed[step: step.id] {
        if polished.isOptional, !step.isOptional {
          throw .weakensNegativeCheck(step.id, check: check)
        }
      } else if index <= firstAfter {
        throw .weakensNegativeCheck(step.id, check: check)
      }
    }
  }
}
