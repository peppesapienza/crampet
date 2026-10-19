/// What `doctor` found about this Mac: one check per tool Crampet needs, each with what to do
/// when it failed.
public struct DoctorReport: Sendable, Hashable {
  /// In the order they're shown: the tools runs need, then those only agents need.
  public let checks: [Check]

  public init(checks: [Check]) {
    self.checks = checks
  }

  /// Whether every check that runs need passed. `crampet doctor` exits 2 when not.
  public var canRun: Bool {
    checks.allSatisfy { $0.item.requirement != .runs || $0.status == .passed }
  }

  /// Whether every check passed, those agents need (author, heal) included.
  public var allPassed: Bool { checks.allSatisfy { $0.status == .passed } }

  public struct Check: Sendable, Hashable {
    public enum Item: Sendable, Hashable, CaseIterable {
      /// The selected Xcode, and whether it's new enough.
      case xcode
      /// The iOS simulators that can boot.
      case simulators
      /// Where CrampetDriver's sources are, and why there (D55).
      case driverSources
      /// Building CrampetDriver, or finding it in the cache.
      case driver
      /// The `claude` CLI and its version.
      case claudeCode
      /// An API key or a Claude login that answers a real request (ADR-0012).
      case agentSignIn

      public var title: String {
        switch self {
        case .xcode: "Xcode"
        case .simulators: "Simulators"
        case .driverSources: "Driver sources"
        case .driver: "CrampetDriver"
        case .claudeCode: "Claude Code"
        case .agentSignIn: "Agent sign-in"
        }
      }

      public var requirement: Requirement {
        switch self {
        case .xcode, .simulators, .driverSources, .driver: .runs
        case .claudeCode, .agentSignIn: .agents
        }
      }
    }

    public enum Status: Sendable, Hashable {
      case passed
      case failed
      /// Not checked, because a check it depends on failed.
      case skipped
    }

    /// What can't work without the item.
    public enum Requirement: Sendable, Hashable {
      /// Every run, deterministic ones included.
      case runs
      /// Only agents: `crampet author` and healing. Runs with `--heal off` work without it
      /// (boundary 4).
      case agents
    }

    public let item: Item
    public let status: Status
    /// What was found (`Xcode 27.0 (27A266a)`) or what went wrong.
    public let summary: String
    /// What to do about a failure.
    public let hint: String?

    public init(item: Item, status: Status, summary: String, hint: String? = nil) {
      self.item = item
      self.status = status
      self.summary = summary
      self.hint = hint
    }
  }
}
