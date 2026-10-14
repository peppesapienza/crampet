import CrampetPrimitives
import CrampetYAML

extension ProjectConfig {
  /// The config in canonical form, as flow files are written (D22): fixed key order and layout,
  /// defaults left out. `ProjectConfig(yaml: config.yaml)` is `config`.
  ///
  /// Text from the app (prompt titles and buttons, labels) is always double-quoted; names (paths,
  /// schemes, environments, models) only when plain YAML would misread them. Comments aren't kept
  /// (O4).
  public var yaml: String {
    var writer = ConfigWriter()
    writer.write(self)
    return writer.text
  }
}

private struct ConfigWriter: YAMLWriting {
  private typealias Key = ProjectConfig.CodingKeys

  var lines: [String] = []

  mutating func write(_ config: ProjectConfig) {
    line(0, Key.crampet, "\(ProjectConfig.formatVersion)")
    write(config.targets)
    write(config.device)
    if !config.environments.isEmpty {
      line(0, Key.environments)
      for (name, environment) in config.environments.sorted(by: { $0.key < $1.key }) {
        let secrets = environment.secrets
        let value =
          secrets.isEmpty
          ? "{}"
          : map([(ProjectConfig.Environment.CodingKeys.secrets, list(secrets.map(flowPlain)))])
        line(1, AnyKey(plain(name)), value)
      }
    }
    write(config.defaults)
    if !config.interruptions.isEmpty {
      line(0, Key.interruptions)
      for interruption in config.interruptions { write(interruption) }
    }
    if config.evidence != ProjectConfig.Evidence() {
      line(0, Key.evidence)
      line(
        1, ProjectConfig.Evidence.CodingKeys.screenshots, config.evidence.screenshots.rawValue)
    }
    write(config.healing)
    write(config.agents)
    if !config.dangerousLabels.isEmpty {
      line(0, Key.dangerousLabels, list(config.dangerousLabels.map(quoted)))
    }
  }

  private mutating func write(_ targets: ProjectConfig.Targets) {
    typealias TargetKey = ProjectConfig.IOSTarget.CodingKeys
    line(0, Key.targets)
    guard let ios = targets.ios else { return }
    line(1, ProjectConfig.Targets.CodingKeys.ios)
    switch ios.container {
    case .project(let path): line(2, TargetKey.project, plain(path))
    case .workspace(let path): line(2, TargetKey.workspace, plain(path))
    }
    line(2, TargetKey.scheme, plain(ios.scheme))
    if ios.configuration != ProjectConfig.IOSTarget.defaultConfiguration {
      line(2, TargetKey.configuration, plain(ios.configuration))
    }
    line(2, TargetKey.bundleId, plain(ios.bundleID))
  }

  private mutating func write(_ device: ProjectConfig.Device) {
    typealias DeviceKey = ProjectConfig.Device.CodingKeys
    guard device != ProjectConfig.Device() else { return }
    line(0, Key.device)
    if device.locale != ProjectConfig.Device.defaultLocale {
      line(1, DeviceKey.locale, plain(device.locale))
    }
    if let ios = device.ios {
      typealias IOSKey = ProjectConfig.IOSDevice.CodingKeys
      var pairs: [(any CodingKey, String)] = [(IOSKey.model, flowPlain(ios.model))]
      if let runtime = ios.runtime { pairs.append((IOSKey.runtime, flowPlain(runtime))) }
      line(1, DeviceKey.ios, map(pairs))
    }
  }

  private mutating func write(_ defaults: ProjectConfig.Defaults) {
    typealias DefaultsKey = ProjectConfig.Defaults.CodingKeys
    guard defaults != ProjectConfig.Defaults() else { return }
    line(0, Key.defaults)
    if defaults.timeout != ProjectConfig.Defaults.defaultTimeout {
      line(1, DefaultsKey.timeoutMs, "\(defaults.timeout.milliseconds)")
    }
    if defaults.verificationRuns != ProjectConfig.Defaults.defaultVerificationRuns {
      line(1, DefaultsKey.verificationRuns, "\(defaults.verificationRuns)")
    }
  }

  private mutating func write(_ interruption: ProjectConfig.Interruption) {
    typealias InterruptionKey = ProjectConfig.Interruption.CodingKeys
    lines.append("  - \(InterruptionKey.title.stringValue): \(quoted(interruption.title))")
    if let buttons = interruption.buttons {
      line(2, InterruptionKey.buttons, list(buttons.map(quoted)))
    }
    line(2, InterruptionKey.press, quoted(interruption.press))
  }

  private mutating func write(_ healing: ProjectConfig.Healing) {
    typealias HealingKey = ProjectConfig.Healing.CodingKeys
    typealias AutoApplyKey = ProjectConfig.AutoApply.CodingKeys
    guard healing != ProjectConfig.Healing() else { return }
    line(0, Key.healing)
    if healing.mode != .propose { line(1, HealingKey.mode, healing.mode.rawValue) }
    let autoApply = healing.autoApply
    let defaults = ProjectConfig.AutoApply()
    var pairs: [(any CodingKey, String)] = []
    if autoApply.maxOps != defaults.maxOps {
      pairs.append((AutoApplyKey.maxOps, "\(autoApply.maxOps)"))
    }
    if autoApply.allowedOps != defaults.allowedOps {
      pairs.append((AutoApplyKey.allowedOps, list(autoApply.allowedOps.map(\.rawValue))))
    }
    if autoApply.minConfidence != defaults.minConfidence {
      pairs.append((AutoApplyKey.minConfidence, "\(autoApply.minConfidence)"))
    }
    if !pairs.isEmpty { line(1, HealingKey.autoApply, map(pairs)) }
  }

  private mutating func write(_ agents: ProjectConfig.Agents) {
    typealias AgentKey = ProjectConfig.Agent.CodingKeys
    let changed = ProjectConfig.AgentRole.allCases.filter {
      agents[$0] != ProjectConfig.Agent(budget: $0.defaultBudget)
    }
    guard !changed.isEmpty else { return }
    line(0, Key.agents)
    for role in changed {
      let agent = agents[role]
      line(1, AnyKey(role.rawValue))
      if let model = agent.model { line(2, AgentKey.model, plain(model)) }
      if let budget = agent.budget, let defaults = role.defaultBudget, budget != defaults {
        line(2, AgentKey.budget, self.budget(budget, defaults: defaults))
      }
    }
  }

  /// The limits that differ from `defaults`.
  private func budget(_ budget: ProjectConfig.Budget, defaults: ProjectConfig.Budget) -> String {
    typealias BudgetKey = ProjectConfig.Budget.CodingKeys
    var pairs: [(any CodingKey, String)] = []
    if budget.maxTurns != defaults.maxTurns {
      pairs.append((BudgetKey.maxTurns, "\(budget.maxTurns)"))
    }
    if budget.maxUSD != defaults.maxUSD { pairs.append((BudgetKey.maxUsd, "\(budget.maxUSD)")) }
    if budget.maxTime != defaults.maxTime {
      pairs.append((BudgetKey.maxMinutes, "\(budget.maxTime.components.seconds / 60)"))
    }
    return map(pairs)
  }
}
