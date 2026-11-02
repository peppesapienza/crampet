import CrampetFlows
import CrampetPrimitives

/// A patch a heal may propose: one that passes the patch invariants of docs/07-healing.md
/// (Pipeline step 5), which `init` checks against the flow it patches. It repairs *how* steps are
/// done, never *what* they check (boundary 6).
///
/// - Steps that are `locked` or assertions stay exactly as they are, so the assertion count can't
///   fall.
/// - Every other step keeps its id, order, intent, action and options. Only its selector, fallbacks
///   and scrolling may change.
/// - New steps may be added, but not locked ones. The flow's own fields don't change.
/// - At most `maxOperations` operations (default 5). A larger patch means the journey changed.
public struct HealPatch: Hashable, Sendable {
  public static let defaultMaxOperations = 5

  public let patch: FlowPatch
  public let base: Flow
  public let patched: Flow
  /// What it changes, for the heal policy's `allowedOps`.
  public let changes: Set<Change>

  public init(
    _ patch: FlowPatch, on base: Flow, maxOperations: Int = Self.defaultMaxOperations
  ) throws(Violation) {
    guard !patch.operations.isEmpty else { throw .changesNothing }
    guard patch.operations.count <= maxOperations else {
      throw .tooLarge(operations: patch.operations.count, limit: maxOperations)
    }
    let patched: Flow
    do {
      patched = try patch.applied(to: base)
    } catch {
      throw .doesNotApply(CrampetError(wrapping: error, code: .flowInvalid))
    }
    guard patched != base else { throw .changesNothing }
    if let field = base.changedField(in: patched) { throw .changesFlow(field) }

    var changes = Set<Change>()
    for step in base.steps {
      let healed = patched[step: step.id]
      if step.isProtected {
        guard healed == step else { throw .changesProtectedStep(step.id) }
        continue
      }
      guard let healed else { throw .removesStep(step.id) }
      changes.formUnion(try step.changes(to: healed))
    }
    let baseIDs = Set(base.steps.map(\.id))
    guard patched.steps.map(\.id).filter(baseIDs.contains) == base.steps.map(\.id) else {
      throw .reordersSteps
    }
    for step in patched.steps where !baseIDs.contains(step.id) {
      guard !step.isLocked else { throw .addsLockedStep(step.id) }
      changes.insert(Change(inserted: step))
    }

    self.patch = patch
    self.base = base
    self.patched = patched
    self.changes = changes
  }
}

extension HealPatch {
  /// The kinds of change Pipeline step 5 allows, as the heal policy's `allowedOps` names them.
  /// `override` comes with per-platform selector overrides (#71).
  public enum Change: String, Hashable, Sendable, CaseIterable {
    /// A step's main selector.
    case selector
    case fallback
    /// A new `waitFor` step.
    case waitFor
    /// A new `optional` step, e.g. dismissing a sheet that may show.
    case optionalStep
    /// New steps that reach the same intent, e.g. through a new intermediate screen.
    case insertSteps
    /// A `scrollUntilVisible` step's direction or count.
    case scroll

    init(inserted step: Step) {
      if case .waitFor = step.action {
        self = .waitFor
      } else if step.isOptional {
        self = .optionalStep
      } else {
        self = .insertSteps
      }
    }
  }

  /// Why a patch isn't one a heal may propose. The Healer gets `description` back as
  /// `propose_patch`'s error, and the heal ends as `NeedsHuman` if it can't do better.
  public enum Violation: Error, Hashable, Sendable, CustomStringConvertible {
    case changesNothing
    /// The journey changed: more than a heal should repair.
    case tooLarge(operations: Int, limit: Int)
    case doesNotApply(CrampetError)
    /// The flow's own fields, by their key in a flow file (`intent`, `preconditions`).
    case changesFlow(String)
    case changesProtectedStep(Step.ID)
    case removesStep(Step.ID)
    case reordersSteps
    /// What it changes, by its key in a flow file (`intent`, `tapOn`).
    case changesStep(Step.ID, String)
    case addsLockedStep(Step.ID)

    public var description: String {
      switch self {
      case .changesNothing:
        "The patch changes nothing"
      case .tooLarge(let operations, let limit):
        """
        The patch has \(operations) operations and a heal has at most \(limit): the journey \
        looks changed, so a person should look at it
        """
      case .doesNotApply(let error):
        error.message
      case .changesFlow(let field):
        "The patch changes the flow's `\(field)`: a heal changes only steps"
      case .changesProtectedStep(let id):
        """
        Step `\(id)` is locked or an assertion: a heal can't change or remove it, since that \
        could hide a regression
        """
      case .removesStep(let id):
        "The patch removes step `\(id)`: a heal keeps every step and changes how it's done"
      case .reordersSteps:
        "The patch reorders steps: a heal keeps their order and may only insert new ones"
      case .changesStep(let id, let what):
        """
        The patch changes step `\(id)`'s `\(what)`: a heal changes only a step's selector, \
        fallbacks and scrolling
        """
      case .addsLockedStep(let id):
        "The patch adds step `\(id)` locked: only a person locks a step"
      }
    }
  }
}

extension Step {
  /// Heals may not change or remove it (boundary 6).
  fileprivate var isProtected: Bool { isLocked || action.isAssertion }

  /// What a heal changes between it and `healed`, the step with the same id in the patched flow.
  fileprivate func changes(to healed: Step) throws(HealPatch.Violation) -> Set<HealPatch.Change> {
    let fields: [(String, Bool)] = [
      ("intent", intent == healed.intent),
      ("optional", isOptional == healed.isOptional),
      ("timeoutMs", timeout == healed.timeout),
      ("locked", isLocked == healed.isLocked),
      ("note", note == healed.note),
    ]
    if let field = fields.first(where: { !$0.1 })?.0 { throw .changesStep(id, field) }
    guard let changes = action.changes(to: healed.action) else {
      throw .changesStep(id, action.kind.rawValue)
    }
    return changes
  }
}

extension Step.Action {
  /// What changes between it and `healed`, or `nil` when something other than a selector, the
  /// fallbacks or scrolling does.
  fileprivate func changes(to healed: Self) -> Set<HealPatch.Change>? {
    switch (self, healed) {
    case (.tapOn(let target), .tapOn(let healedTarget)):
      return target.changes(to: healedTarget)
    case (.inputText(let input), .inputText(let healedInput)):
      guard input.text == healedInput.text, input.mode == healedInput.mode else { return nil }
      guard let target = input.target, let healedTarget = healedInput.target else {
        return input == healedInput ? [] : nil
      }
      return target.changes(to: healedTarget)
    case (.scrollUntilVisible(let scroll), .scrollUntilVisible(let healedScroll)):
      var changes = scroll.target.changes(to: healedScroll.target)
      let healedScrolling = (healedScroll.direction, healedScroll.maxScrolls)
      if (scroll.direction, scroll.maxScrolls) != healedScrolling {
        changes.insert(.scroll)
      }
      return changes
    case (.waitFor(let wait), .waitFor(let healedWait)):
      guard wait.state == healedWait.state else { return nil }
      return wait.selector == healedWait.selector ? [] : [.selector]
    default:
      return self == healed ? [] : nil
    }
  }
}

extension Step.Target {
  fileprivate func changes(to healed: Self) -> Set<HealPatch.Change> {
    var changes = Set<HealPatch.Change>()
    if selector != healed.selector { changes.insert(.selector) }
    if fallbacks != healed.fallbacks { changes.insert(.fallback) }
    return changes
  }
}

extension Flow {
  /// The first of its own fields, by key, that differs in `patched`.
  fileprivate func changedField(in patched: Flow) -> String? {
    let fields: [(String, Bool)] = [
      ("id", id == patched.id),
      ("name", name == patched.name),
      ("intent", intent == patched.intent),
      ("tags", tags == patched.tags),
      ("env", environments == patched.environments),
      ("preconditions", preconditions == patched.preconditions),
    ]
    return fields.first { !$0.1 }?.0
  }
}
