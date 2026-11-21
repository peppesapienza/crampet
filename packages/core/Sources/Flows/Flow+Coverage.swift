extension Flow {
  /// More acting steps than this in a row, with no assertion between them, is a long run (O9).
  public static let maxUnassertedActions = 5

  /// Where a flow asserts too little for a run to show its actions did what they're for (O9): a
  /// heal could rebind such a tap to another element and the flow would still pass.
  public enum CoverageWarning: Hashable, Sendable, CustomStringConvertible {
    /// Nothing is asserted after this step, the flow's last action.
    case nothingAssertedAfter(Step.ID)
    /// These acting steps, more than `maxUnassertedActions`, have no assertion between them.
    case unassertedRun([Step.ID])

    public var description: String {
      switch self {
      case .nothingAssertedAfter(let step):
        "Nothing is asserted after `\(step)`, the last action: the flow passes whatever it did"
      case .unassertedRun(let steps):
        """
        `\(steps.first ?? "")` to `\(steps.last ?? "")` are \(steps.count) actions with no \
        assertion between them (more than \(Flow.maxUnassertedActions))
        """
      }
    }
  }

  /// Deterministic, so synthesis and the flow-set checks warn alike (O9): the long runs in step
  /// order, then the end.
  public var coverageWarnings: [CoverageWarning] {
    var warnings: [CoverageWarning] = []
    var run: [Step.ID] = []
    for step in steps {
      switch step.action.coverage {
      case .acts:
        run.append(step.id)
      case .checks:
        if run.count > Self.maxUnassertedActions { warnings.append(.unassertedRun(run)) }
        run = []
      case .neither:
        break
      }
    }
    if run.count > Self.maxUnassertedActions { warnings.append(.unassertedRun(run)) }
    if let last = run.last { warnings.append(.nothingAssertedAfter(last)) }
    return warnings
  }
}

extension Step.Action {
  fileprivate enum Coverage { case acts, checks, neither }

  /// What a step counts as for `coverageWarnings` (O9). A `runFlow` checks: the called flow is
  /// checked on its own. Scrolling, waiting and hiding the keyboard move nothing along.
  fileprivate var coverage: Coverage {
    switch self {
    case .launchApp, .tapOn, .inputText, .handleAlert: .acts
    case .assertVisible, .assertNotVisible, .assertText, .runFlow: .checks
    case .hideKeyboard, .scrollUntilVisible, .waitFor: .neither
    }
  }
}
