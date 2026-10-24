/// What `doctor` found about this Mac: one check per tool Crampet needs, each with what to do
/// when it failed.
public struct DoctorReport: Sendable, Hashable {
  /// In the order they're shown: the tools runs need, then those only agents need.
  public let checks: [Check]

  public init(checks: [Check]) {
    self.checks = checks
  }

  /// The report of checks that came in as they finished, put in the order they're shown.
  public init(unordered checks: some Sequence<Check>) {
    let order = Check.Item.allCases
    self.checks = checks.sorted { order.firstIndex(of: $0.item)! < order.firstIndex(of: $1.item)! }
  }

  /// Whether every check that runs need passed or only warned. `crampet doctor` exits 2 when not.
  public var canRun: Bool {
    checks.allSatisfy { $0.item.requirement != .runs || $0.status.isUsable }
  }

  /// Whether every check passed or only warned, those agents need (author, heal) included.
  public var allPassed: Bool { checks.allSatisfy(\.status.isUsable) }

  public var hasWarnings: Bool { checks.contains { $0.status == .warned } }

  /// What the checks add up to, for the front-ends to word.
  public enum Verdict: Sendable, Hashable {
    /// Runs and agents work (warnings aside).
    case ready
    /// Runs work; the agents (author, healing) need the fixes.
    case readyForRuns
    /// Something every run needs failed.
    case notReady
  }

  public var verdict: Verdict { allPassed ? .ready : canRun ? .readyForRuns : .notReady }

  public struct Check: Sendable, Hashable {
    public enum Item: Sendable, Hashable, CaseIterable {
      /// The selected Xcode, and whether it's new enough.
      case xcode
      /// The iOS simulators that can boot.
      case simulators
      /// Where CrampetDriver is, built or as sources, and why there (D55).
      case driverLocation
      /// Building CrampetDriver or finding it in the cache; for an install's built driver, whether
      /// the selected Xcode built it.
      case driver
      /// The `claude` CLI and its version.
      case claudeCode
      /// An API key or a Claude login that answers a real request (ADR-0012).
      case agentSignIn

      public var title: String {
        switch self {
        case .xcode: "Xcode"
        case .simulators: "Simulators"
        case .driverLocation: "Driver location"
        case .driver: "CrampetDriver"
        case .claudeCode: "Claude Code"
        case .agentSignIn: "Agent sign-in"
        }
      }

      /// What the check looks at, for a front-end to show while it runs.
      public var purpose: String {
        switch self {
        case .xcode: "The selected Xcode, and whether it's new enough"
        case .simulators: "The iOS simulators that can boot"
        case .driverLocation: "Where CrampetDriver, which drives the app, is"
        case .driver: "CrampetDriver built for this Xcode, which the first time takes a moment"
        case .claudeCode: "The `claude` command the agents run"
        case .agentSignIn: "That Claude answers a request with your login or API key"
        }
      }

      public var requirement: Requirement {
        switch self {
        case .xcode, .simulators, .driverLocation, .driver: .runs
        case .claudeCode, .agentSignIn: .agents
        }
      }
    }

    public enum Status: Sendable, Hashable {
      case passed
      /// Usable, but worth a look; doesn't change the exit code. An install's driver built with
      /// another Xcode: whether it runs isn't measured yet (#145).
      case warned
      case failed
      /// Not checked, because a check it depends on failed.
      case skipped

      var isUsable: Bool { self == .passed || self == .warned }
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

/// A `doctor` in progress: its checks as they finish, or the whole report. Use one of the two, as
/// each reads the checks.
public struct DoctorRun: Sendable {
  private let stream: AsyncStream<DoctorReport.Check>

  public init(checks: AsyncStream<DoctorReport.Check>) {
    stream = checks
  }

  /// Each check as it finishes; the stream ends with the last. Stopping early stops the checks.
  public func checks() -> AsyncStream<DoctorReport.Check> { stream }

  /// Waits for every check.
  public func report() async -> DoctorReport {
    var checks: [DoctorReport.Check] = []
    for await check in stream { checks.append(check) }
    return DoctorReport(unordered: checks)
  }
}
