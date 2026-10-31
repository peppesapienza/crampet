import CrampetPrimitives

/// A project's `.crampet/crampet.yaml` (docs/03-domain-model.md, Projects): what to build and run,
/// on which device, and the policies of runs, heals and agents. Every section defaults to the
/// owner's decisions, so a config only says what differs. Sections other contexts consume are plain
/// settings here; `Engine` maps them to those contexts' types.
public struct ProjectConfig: Sendable, Hashable {
  /// The `crampet:` version this Crampet reads; like the flow format's, unstable while 0 (D17).
  public static let formatVersion = 0

  /// `project.id`: the UUID `crampet init` writes, so the project keeps its identity on every
  /// clone, machine and CI runner (D36). Required.
  public let id: ProjectID
  public let targets: Targets
  public let device: Device
  /// By name (`staging`); `crampet run --env` picks one.
  public let environments: [String: Environment]
  public let defaults: Defaults
  /// The project's own OS noise: prompts the runner answers while a step waits (D15).
  public let interruptions: [Interruption]
  public let evidence: Evidence
  public let healing: Healing
  public private(set) var agents: Agents
  /// Agents may not tap elements with these labels until the user confirms (docs/06-agents.md).
  public let dangerousLabels: [String]

  /// - Throws: `CONFIG_INVALID` when `targets` names no platform.
  public init(
    id: ProjectID, targets: Targets, device: Device = Device(),
    environments: [String: Environment] = [:],
    defaults: Defaults = Defaults(), interruptions: [Interruption] = [],
    evidence: Evidence = Evidence(), healing: Healing = Healing(), agents: Agents = Agents(),
    dangerousLabels: [String] = []
  ) throws {
    guard !targets.platforms.isEmpty else {
      throw CrampetError(
        code: .configInvalid, message: "`targets` names no platform",
        hint: "Add the app's iOS target: `ios: { project: …, scheme: …, bundleId: … }`")
    }
    self.id = id
    self.targets = targets
    self.device = device
    self.environments = environments
    self.defaults = defaults
    self.interruptions = interruptions
    self.evidence = evidence
    self.healing = healing
    self.agents = agents
    self.dangerousLabels = dangerousLabels
  }

  /// This config with `agents` in place of its own.
  public func replacing(agents: Agents) -> ProjectConfig {
    var copy = self
    copy.agents = agents
    return copy
  }
}

// MARK: - Targets

extension ProjectConfig {
  /// The app to build and run, per platform. v1 runs iOS only (ADR-0008).
  public struct Targets: Sendable, Hashable {
    public let ios: IOSTarget?

    public init(ios: IOSTarget? = nil) {
      self.ios = ios
    }

    /// The platforms with a target: those a flow applies to unless it says otherwise.
    public var platforms: [Platform] { ios == nil ? [] : [.ios] }

    /// What `BuildStrategy` builds for `platform`.
    ///
    /// - Throws: `UNSUPPORTED` when the config has no target for it.
    public func target(for platform: Platform) throws -> AppTarget {
      guard platform == .ios, let ios else {
        throw CrampetError(
          code: .unsupported, message: "crampet.yaml has no \(platform.rawValue) target",
          hint: "Its targets are for \(platforms.map(\.rawValue).joined(separator: ", "))")
      }
      return .ios(ios)
    }
  }

  /// An iOS app target: how `xcodebuild` builds it and the bundle id it installs as.
  public struct IOSTarget: Sendable, Hashable {
    /// What holds the scheme. Paths are relative to the repository root (the folder that holds
    /// `.crampet/`).
    public enum Container: Sendable, Hashable {
      case project(String)
      case workspace(String)

      public var path: String {
        switch self {
        case .project(let path), .workspace(let path): path
        }
      }
    }

    public static let defaultConfiguration = "Debug"

    public let container: Container
    public let scheme: String
    public let configuration: String
    public let bundleID: String

    public init(
      container: Container, scheme: String, configuration: String = defaultConfiguration,
      bundleID: String
    ) {
      self.container = container
      self.scheme = scheme
      self.configuration = configuration
      self.bundleID = bundleID
    }
  }
}

// MARK: - Device

extension ProjectConfig {
  /// The device runs and authoring sessions use: pinned, so screen text and layout don't depend on
  /// the host (docs/02-architecture.md §6).
  public struct Device: Sendable, Hashable {
    /// en_US unless a project says otherwise (D29).
    public static let defaultLocale = "en_US"

    /// The device's language and region, as a locale identifier (`de_DE`); for every platform.
    public let locale: String
    public let ios: IOSDevice?

    public init(locale: String = defaultLocale, ios: IOSDevice? = nil) {
      self.locale = locale
      self.ios = ios
    }
  }

  /// The model runs need and, optionally, its OS: a simulator to find, or to create (#199).
  public struct IOSDevice: Sendable, Hashable {
    /// The model's name, as `simctl` lists it: `iPhone 17`.
    public let model: String
    /// The OS version, `27` (any 27.x) or `27.0`; the newest installed one when `nil`.
    public let os: String?

    public init(model: String, os: String? = nil) {
      self.model = model
      self.os = os
    }
  }
}

// MARK: - Environments, defaults, interruptions, evidence

extension ProjectConfig {
  /// What an environment's flows may read (D35, D40): the names, never the values. The values
  /// are in the environment's gitignored `.crampet/env/<name>.env`, or in env vars the pipeline
  /// sets: `NAME` for a variable, `SECRET_NAME` for a secret.
  public struct Environment: Sendable, Hashable {
    /// The `${vars.NAME}` it gives values to: only these are read from env vars and the file (an
    /// allow-list, so a flow can't read any of the process's env vars).
    public let vars: [String]
    /// The `${secrets.NAME}` its flows need: checked before a run, and the only names agents see
    /// (docs/02-architecture.md §6).
    public let secrets: [String]

    /// - Throws: `CONFIG_INVALID` for a name that isn't `[A-Za-z_][A-Za-z0-9_]*`, or one listed
    ///   twice or as both a variable and a secret.
    public init(vars: [String] = [], secrets: [String] = []) throws {
      if let name = (vars + secrets).first(where: { !$0.isVariableName }) {
        throw CrampetError(
          code: .configInvalid, message: "`\(name)` isn't a variable name",
          hint: "A name is letters, digits and _, and doesn't start with a digit")
      }
      if let name = (vars + secrets).firstDuplicateName {
        let both = vars.contains(name) && secrets.contains(name)
        throw CrampetError(
          code: .configInvalid,
          message: both ? "`\(name)` is both a variable and a secret" : "`\(name)` is listed twice",
          hint: both ? "A secret's value is never logged; a variable's is" : nil)
      }
      self.vars = vars
      self.secrets = secrets
    }
  }

  public struct Defaults: Sendable, Hashable {
    /// How long a step waits for its element when it has no `timeoutMs`: 10 s (D14).
    public let timeout: Duration
    /// How many clean runs in a row make a flow golden or verify a heal: 3.
    public let verificationRuns: Int

    /// - Throws: `CONFIG_INVALID` when either isn't positive.
    public init(timeout: Duration, verificationRuns: Int) throws {
      guard timeout > .zero else {
        throw CrampetError(code: .configInvalid, message: "The timeout must be positive")
      }
      guard verificationRuns > 0 else {
        throw CrampetError(
          code: .configInvalid, message: "There must be at least one verification run")
      }
      self.init(unchecked: timeout, verificationRuns)
    }

    public init() {
      self.init(unchecked: .seconds(10), 3)
    }

    private init(unchecked timeout: Duration, _ verificationRuns: Int) {
      self.timeout = timeout
      self.verificationRuns = verificationRuns
    }
  }

  /// A prompt that isn't part of any journey (an app's rating prompt) and the button that
  /// answers it, matched exactly in the device's language (D15, D29).
  public struct Interruption: Sendable, Hashable {
    public let title: String
    /// When set, the prompt's buttons must be exactly these, in order.
    public let buttons: [String]?
    public let press: String

    /// - Throws: `CONFIG_INVALID` when `buttons` doesn't include `press`.
    public init(title: String, buttons: [String]? = nil, press: String) throws {
      if let buttons, !buttons.contains(press) {
        throw CrampetError(
          code: .configInvalid,
          message:
            "`\(press)` isn't one of the prompt's buttons (\(buttons.joined(separator: ", ")))")
      }
      self.title = title
      self.buttons = buttons
      self.press = press
    }
  }

  /// What a run keeps besides every step's snapshot (D26).
  public struct Evidence: Sendable, Hashable {
    public enum Screenshots: String, Sendable, CaseIterable {
      /// Only of the screen a flow failed on (the default).
      case divergence
      /// After every step, too.
      case everyStep = "every-step"
    }

    public let screenshots: Screenshots

    public init(screenshots: Screenshots = .divergence) {
      self.screenshots = screenshots
    }
  }
}

// MARK: - Healing

extension ProjectConfig {
  /// The heal policy (docs/07-healing.md, Heal policy). Heal sessions' budgets are the healer's,
  /// under `agents`.
  public struct Healing: Sendable, Hashable {
    public enum Mode: String, Sendable, CaseIterable {
      /// Failures aren't healed.
      case off
      /// Verified heals become proposals for a human to accept (Q5, the default).
      case propose
      /// Proposals `autoApply` allows are applied to the working tree.
      case auto
    }

    public let mode: Mode
    /// Only consulted when `mode` is `auto`.
    public let autoApply: AutoApply

    public init(mode: Mode = .propose, autoApply: AutoApply = AutoApply()) {
      self.mode = mode
      self.autoApply = autoApply
    }
  }

  /// Which proposals `mode: auto` applies without a human.
  public struct AutoApply: Sendable, Hashable {
    /// The kinds of change a heal may make (docs/07-healing.md, Pipeline step 5).
    public enum Change: String, Sendable, CaseIterable {
      case selector
      case fallback
      /// A per-platform selector override.
      case override
      case waitFor
      /// An added `optional` step that dismisses something.
      case optionalStep
      /// Inserted steps that reach the same intent (a new intermediate screen).
      case insertSteps
      case scroll
    }

    /// The most patch operations a proposal may have: 2.
    public let maxOps: Int
    /// `selector`, `fallback`, `waitFor`.
    public let allowedOps: [Change]
    /// The least triage confidence, from 0 to 1: 0.9.
    public let minConfidence: Double

    /// - Throws: `CONFIG_INVALID` when `maxOps` isn't positive or `minConfidence` isn't between
    ///   0 and 1.
    public init(maxOps: Int, allowedOps: [Change], minConfidence: Double) throws {
      guard maxOps > 0 else {
        throw CrampetError(code: .configInvalid, message: "`maxOps` must be at least 1")
      }
      guard (0...1).contains(minConfidence) else {
        throw CrampetError(
          code: .configInvalid, message: "`minConfidence` must be between 0 and 1")
      }
      self.init(unchecked: maxOps, allowedOps, minConfidence)
    }

    public init() {
      self.init(unchecked: 2, [.selector, .fallback, .waitFor], 0.9)
    }

    private init(unchecked maxOps: Int, _ allowedOps: [Change], _ minConfidence: Double) {
      self.maxOps = maxOps
      self.allowedOps = allowedOps
      self.minConfidence = minConfidence
    }
  }
}

// MARK: - Agents

extension ProjectConfig {
  /// The agent roles of docs/06-agents.md §1, as `agents:` names them.
  public enum AgentRole: String, Sendable, CaseIterable {
    case planner
    case `operator`
    case synthesizer
    case triage
    case healer

    /// The budget of the session the role runs, for the roles that loop: the operator's
    /// authoring session, the healer's heal session (Q10). The others are single calls.
    public var defaultBudget: Budget? {
      switch self {
      case .operator: .authoring
      case .healer: .heal
      case .planner, .synthesizer, .triage: nil
      }
    }

    /// The role's settings when `agents:` doesn't mention it.
    public var defaultAgent: Agent { Agent(program: nil, model: nil, budget: defaultBudget) }

    /// `defaultBudget`, which a config's budget for the role starts from.
    ///
    /// - Throws: `CONFIG_INVALID` for a single-call role, which has no budget.
    func sessionBudget() throws -> Budget {
      guard let defaultBudget else {
        throw CrampetError(
          code: .configInvalid, message: "The \(rawValue) is a single call; it has no budget",
          hint: "Budgets apply to the operator and the healer")
      }
      return defaultBudget
    }
  }

  /// The coding agent a role runs on (#197). Claude Code is the only one until Codex (#198).
  public enum AgentProgram: String, Sendable, CaseIterable {
    case claude
  }

  /// A role's agent, model and budget.
  public struct Agent: Sendable, Hashable {
    /// The project's default when `nil`.
    public let program: AgentProgram?
    /// One of the agent's aliases (`sonnet`) or a full model id; the role's default when `nil`
    /// (D12). It names that agent's models, so `Agents.setting` drops it when `program` changes.
    public let model: String?
    /// `nil` for single-call roles.
    public let budget: Budget?

    /// - Parameter budget: The role's default when `nil`.
    /// - Throws: `CONFIG_INVALID` when `role` is a single call and `budget` is set.
    public init(
      role: AgentRole, program: AgentProgram? = nil, model: String? = nil, budget: Budget? = nil
    ) throws {
      if budget != nil { _ = try role.sessionBudget() }
      self.init(program: program, model: model, budget: budget ?? role.defaultBudget)
    }

    fileprivate init(program: AgentProgram?, model: String?, budget: Budget?) {
      self.program = program
      self.model = model
      self.budget = budget
    }
  }

  /// Every role's settings: the defaults, with what `agents:` overrides.
  public struct Agents: Sendable, Hashable {
    /// Only the roles that differ from their default, so saying a default is the same as leaving
    /// it out.
    private let overrides: [AgentRole: Agent]
    /// The agent a role runs on when it doesn't name one (`agents.default.agent`).
    public let defaultProgram: AgentProgram

    public init(_ overrides: [AgentRole: Agent] = [:], defaultProgram: AgentProgram = .claude) {
      self.overrides = overrides.filter { role, agent in agent != role.defaultAgent }
      self.defaultProgram = defaultProgram
    }

    public subscript(role: AgentRole) -> Agent {
      overrides[role] ?? role.defaultAgent
    }

    /// The agent `role` runs on.
    public func program(for role: AgentRole) -> AgentProgram {
      self[role].program ?? defaultProgram
    }

    /// These settings with `role` on `program` and `model` (`nil`: the defaults), its budget kept.
    /// The role's old model isn't carried to another agent, whose models it doesn't name.
    public func setting(_ role: AgentRole, program: AgentProgram?, model: String?) -> Self {
      let current = self[role]
      let isCarriedOver =
        (program ?? defaultProgram) != self.program(for: role) && model == current.model
      var overrides = self.overrides
      overrides[role] = Agent(
        program: program, model: isCarriedOver ? nil : model, budget: current.budget)
      return Self(overrides, defaultProgram: defaultProgram)
    }
  }

  /// What one agent session may spend before it's stopped (`BUDGET_EXCEEDED`).
  public struct Budget: Sendable, Hashable {
    /// An authoring session's: 80 turns, $5, 20 minutes (Q10).
    public static let authoring = Budget(turns: 80, usd: 5, time: .seconds(20 * 60))
    /// A heal session's: 40 turns, $2, 10 minutes (Q10).
    public static let heal = Budget(turns: 40, usd: 2, time: .seconds(10 * 60))

    public let maxTurns: Int
    public let maxUSD: Double
    public let maxTime: Duration

    /// - Throws: `CONFIG_INVALID` when a limit isn't positive.
    public init(maxTurns: Int, maxUSD: Double, maxTime: Duration) throws {
      guard maxTurns > 0, maxUSD > 0, maxTime > .zero else {
        throw CrampetError(code: .configInvalid, message: "A budget's limits must be positive")
      }
      self.init(turns: maxTurns, usd: maxUSD, time: maxTime)
    }

    private init(turns: Int, usd: Double, time: Duration) {
      maxTurns = turns
      maxUSD = usd
      maxTime = time
    }
  }
}
