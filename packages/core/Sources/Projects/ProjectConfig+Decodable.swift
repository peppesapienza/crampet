import CrampetPrimitives
import CrampetYAML
import Foundation

// How `crampet.yaml` spells a project's config. Read with `ProjectConfig(yaml:)`, which locates
// errors; the `CodingKeys` are also the keys the canonical writer writes. Everything but
// `crampet`, `project` and `targets` has defaults.

extension ProjectConfig: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case crampet, project, targets, device, environments, defaults, interruptions, evidence
    case healing, agents, dangerousLabels
  }

  enum ProjectKeys: String, CodingKey, CaseIterable {
    case id
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "the config")
    let version = try fields.decode(Int.self, forKey: .crampet)
    guard version == Self.formatVersion else {
      throw ReadError(
        at: fields.codingPath + [CodingKeys.crampet],
        "This Crampet reads config format \(Self.formatVersion), not \(version)",
        hint: "Format 0 is unstable; edit the file to match docs/03-domain-model.md")
    }
    let id = try fields.decodeProjectID()
    let targets = try fields.decode(Targets.self, forKey: .targets)
    let device = try fields.decodeIfPresent(Device.self, forKey: .device) ?? Device()
    let environments =
      try fields.decodeIfPresent([String: Environment].self, forKey: .environments) ?? [:]
    let defaults = try fields.decodeIfPresent(Defaults.self, forKey: .defaults) ?? Defaults()
    let interruptions =
      try fields.decodeIfPresent([Interruption].self, forKey: .interruptions) ?? []
    let evidence = try fields.decodeIfPresent(Evidence.self, forKey: .evidence) ?? Evidence()
    let healing = try fields.decodeIfPresent(Healing.self, forKey: .healing) ?? Healing()
    let agents = try fields.decodeIfPresent(Agents.self, forKey: .agents) ?? Agents()
    let dangerousLabels =
      try fields.decodeIfPresent([String].self, forKey: .dangerousLabels) ?? []
    self = try fields.checking(.targets) {
      try ProjectConfig(
        id: id, targets: targets, device: device, environments: environments, defaults: defaults,
        interruptions: interruptions, evidence: evidence, healing: healing, agents: agents,
        dangerousLabels: dangerousLabels)
    }
  }
}

extension KeyedDecodingContainer<ProjectConfig.CodingKeys> {
  /// `project.id`, a UUID (D36).
  fileprivate func decodeProjectID() throws -> ProjectID {
    guard contains(.project) else {
      throw ReadError(
        at: codingPath, "`project` is missing",
        hint: "`crampet init` writes it: `project: { id: <a new UUID, e.g. from uuidgen> }` (D36)")
    }
    let project = try superDecoder(forKey: .project)
      .strictContainer(keyedBy: ProjectConfig.ProjectKeys.self, "project")
    let id = try project.decode(String.self, forKey: .id)
    guard UUID(uuidString: id) != nil else {
      throw ReadError(
        at: project.codingPath + [ProjectConfig.ProjectKeys.id], "`\(id)` isn't a UUID",
        hint: "A project's id is the UUID `crampet init` wrote; keep it as it is (D36)")
    }
    return ProjectID(rawValue: id)
  }
}

extension ProjectConfig.Targets: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case ios
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(
      keyedBy: CodingKeys.self, "targets", later: ProjectConfig.laterPlatforms)
    self.init(ios: try fields.decodeIfPresent(ProjectConfig.IOSTarget.self, forKey: .ios))
  }
}

extension ProjectConfig.IOSTarget: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case project, workspace, scheme, configuration, bundleId
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "an iOS target")
    let project = try fields.decodeIfPresent(String.self, forKey: .project)
    let workspace = try fields.decodeIfPresent(String.self, forKey: .workspace)
    let container: Container =
      switch (project, workspace) {
      case (let project?, nil): .project(project)
      case (nil, let workspace?): .workspace(workspace)
      default:
        throw ReadError(
          at: decoder.codingPath, "An iOS target needs exactly one of `project`, `workspace`",
          hint: "The .xcodeproj or .xcworkspace that holds the scheme, from the repository root")
      }
    self.init(
      container: container, scheme: try fields.decode(String.self, forKey: .scheme),
      configuration: try fields.decodeIfPresent(String.self, forKey: .configuration)
        ?? Self.defaultConfiguration,
      bundleID: try fields.decode(String.self, forKey: .bundleId))
  }
}

extension ProjectConfig.Device: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case locale, ios
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(
      keyedBy: CodingKeys.self, "device", later: ProjectConfig.laterPlatforms)
    self.init(
      locale: try fields.decodeIfPresent(String.self, forKey: .locale) ?? Self.defaultLocale,
      ios: try fields.decodeIfPresent(ProjectConfig.IOSDevice.self, forKey: .ios))
  }
}

extension ProjectConfig.IOSDevice: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case model, runtime
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "an iOS device")
    self.init(
      model: try fields.decode(String.self, forKey: .model),
      runtime: try fields.decodeIfPresent(String.self, forKey: .runtime))
  }
}

extension ProjectConfig.Environment: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case vars, secrets
  }

  public init(from decoder: any Decoder) throws {
    if let name = decoder.codingPath.last?.stringValue, !name.isEnvironmentName {
      throw ReadError(
        at: decoder.codingPath, "`\(name)` isn't an environment name",
        hint: "Use letters, digits, - and _: it names the file env/<name>.env", isAboutKey: true)
    }
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "an environment")
    let vars = try fields.decodeIfPresent([String].self, forKey: .vars) ?? []
    let secrets = try fields.decodeIfPresent([String].self, forKey: .secrets) ?? []
    self = try decoder.checking { try Self(vars: vars, secrets: secrets) }
  }
}

extension ProjectConfig.Defaults: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case timeoutMs, verificationRuns
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "defaults")
    let timeout = try fields.decodeIfPresent(Int.self, forKey: .timeoutMs).map {
      Duration.milliseconds($0)
    }
    let verificationRuns = try fields.decodeIfPresent(Int.self, forKey: .verificationRuns)
    let defaults = Self()
    self = try decoder.checking {
      try Self(
        timeout: timeout ?? defaults.timeout,
        verificationRuns: verificationRuns ?? defaults.verificationRuns)
    }
  }
}

extension ProjectConfig.Interruption: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case title, buttons, press
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "an interruption")
    let title = try fields.decode(String.self, forKey: .title)
    let buttons = try fields.decodeIfPresent([String].self, forKey: .buttons)
    let press = try fields.decode(String.self, forKey: .press)
    self = try fields.checking(.press) { try Self(title: title, buttons: buttons, press: press) }
  }
}

extension ProjectConfig.Evidence: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case screenshots
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "evidence")
    self.init(
      screenshots: try fields.decodeKeywordIfPresent(
        Screenshots.self, forKey: .screenshots, "a screenshots setting") ?? Self().screenshots)
  }
}

extension ProjectConfig.Healing: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case mode, autoApply
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "healing")
    self.init(
      mode: try fields.decodeKeywordIfPresent(Mode.self, forKey: .mode, "a heal mode")
        ?? Self().mode,
      autoApply: try fields.decodeIfPresent(ProjectConfig.AutoApply.self, forKey: .autoApply)
        ?? ProjectConfig.AutoApply())
  }
}

extension ProjectConfig.AutoApply: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case maxOps, allowedOps, minConfidence
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "autoApply")
    let maxOps = try fields.decodeIfPresent(Int.self, forKey: .maxOps)
    let allowedOps = try fields.decodeIfPresent([Change].self, forKey: .allowedOps)
    let minConfidence = try fields.decodeIfPresent(Double.self, forKey: .minConfidence)
    let defaults = Self()
    self = try decoder.checking {
      try Self(
        maxOps: maxOps ?? defaults.maxOps, allowedOps: allowedOps ?? defaults.allowedOps,
        minConfidence: minConfidence ?? defaults.minConfidence)
    }
  }
}

extension ProjectConfig.AutoApply.Change: Decodable {
  public init(from decoder: any Decoder) throws {
    let word = try decoder.singleValueContainer().decode(String.self)
    try self.init(keyword: word, "a heal change", at: decoder.codingPath)
  }
}

extension ProjectConfig.Agents: Decodable {
  /// `agents.default`, beside the roles.
  enum DefaultKeys: String, CodingKey, CaseIterable {
    case agent
  }

  static let defaultKey = "default"

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.container(keyedBy: AnyKey.self)
    var overrides: [ProjectConfig.AgentRole: ProjectConfig.Agent] = [:]
    var defaultProgram = ProjectConfig.AgentProgram.claude
    for key in fields.allKeys {
      if key.stringValue == Self.defaultKey {
        let defaults = try fields.superDecoder(forKey: key)
          .strictContainer(keyedBy: DefaultKeys.self, "the agents' default")
        defaultProgram =
          try defaults.decodeIfPresent(String.self, forKey: .agent).map {
            try ProjectConfig.AgentProgram(
              keyword: $0, "an agent", at: defaults.codingPath + [DefaultKeys.agent])
          } ?? .claude
        continue
      }
      let role = try ProjectConfig.AgentRole(
        keyword: key.stringValue, "an agent role", at: fields.codingPath + [key], isKey: true)
      overrides[role] = try ProjectConfig.Agent(from: fields.superDecoder(forKey: key), role: role)
    }
    self.init(overrides, defaultProgram: defaultProgram)
  }
}

extension ProjectConfig.Agent {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case agent, model, budget
  }

  init(from decoder: any Decoder, role: ProjectConfig.AgentRole) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "an agent")
    let program = try fields.decodeIfPresent(String.self, forKey: .agent).map {
      try ProjectConfig.AgentProgram(
        keyword: $0, "an agent", at: fields.codingPath + [CodingKeys.agent])
    }
    let model = try fields.decodeIfPresent(String.self, forKey: .model)
    let budget: ProjectConfig.Budget? =
      if fields.contains(.budget) {
        try ProjectConfig.Budget(
          from: fields.superDecoder(forKey: .budget),
          replacing: fields.checking(.budget) { try role.sessionBudget() })
      } else {
        nil
      }
    try self.init(role: role, program: program, model: model, budget: budget)
  }
}

extension ProjectConfig.Budget {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case maxTurns, maxUsd, maxMinutes
  }

  /// The limits the mapping sets, the rest from `defaults`.
  init(from decoder: any Decoder, replacing defaults: Self) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "a budget")
    let turns = try fields.decodeIfPresent(Int.self, forKey: .maxTurns)
    let usd = try fields.decodeIfPresent(Double.self, forKey: .maxUsd)
    let minutes = try fields.decodeIfPresent(Int.self, forKey: .maxMinutes)
    self = try decoder.checking {
      try Self(
        maxTurns: turns ?? defaults.maxTurns, maxUSD: usd ?? defaults.maxUSD,
        maxTime: minutes.map { .seconds($0 * 60) } ?? defaults.maxTime)
    }
  }
}

extension ProjectConfig {
  /// Platforms the format will have, which v1 doesn't run yet (ADR-0008).
  static let laterPlatforms = LaterKeys(
    [Platform.android, .web].map(\.rawValue), hint: "This Crampet runs iOS apps only (ADR-0008)")
}
