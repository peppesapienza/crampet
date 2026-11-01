import CrampetPrimitives
import CrampetYAML

extension ProjectConfig {
  /// The config in canonical form, as flow files are written (D22): fixed key order and layout,
  /// defaults left out; `ProjectConfig(yaml: config.yaml)` is `config`. Text from the app (prompt
  /// titles, buttons, labels) is always double-quoted; names only when plain YAML would misread them.
  /// Comments aren't kept (O4).
  public var yaml: String {
    var writer = ConfigWriter()
    writer.write(self)
    return writer.text
  }
}

extension ProjectConfig.Agents {
  /// The `agents:` section as `ProjectConfig.yaml` writes it, for showing what a change saves;
  /// empty when every role is the default.
  public var yaml: String {
    var writer = ConfigWriter()
    writer.write(self)
    return writer.lines.isEmpty ? "" : writer.text
  }
}

private struct ConfigWriter: YAMLWriting {
  private typealias Key = ProjectConfig.CodingKeys
  /// A key and its value as written.
  private typealias Pair = (any CodingKey, String)

  var lines: [String] = []

  mutating func write(_ config: ProjectConfig) {
    line(0, Key.crampet, "\(ProjectConfig.formatVersion)")
    line(0, Key.project)
    line(1, ProjectConfig.ProjectKeys.id, config.id.rawValue)
    write(config.targets)
    section(Key.device, pairs(config.device))
    section(
      Key.environments,
      config.environments.sorted { $0.key < $1.key }.map { name, environment in
        typealias Key = ProjectConfig.Environment.CodingKeys
        let lists = [(Key.vars, environment.vars), (Key.secrets, environment.secrets)]
          .filter { !$0.1.isEmpty }.map { ($0.0, list($0.1.map(flowPlain))) }
        return (AnyKey(plain(name)), lists.isEmpty ? "{}" : map(lists))
      })
    section(Key.defaults, pairs(config.defaults))
    if !config.interruptions.isEmpty {
      line(0, Key.interruptions)
      for interruption in config.interruptions { write(interruption) }
    }
    section(Key.evidence, pairs(config.evidence))
    section(Key.healing, pairs(config.healing))
    write(config.agents)
    if !config.dangerousLabels.isEmpty {
      line(0, Key.dangerousLabels, list(config.dangerousLabels.map(quoted)))
    }
  }

  /// `key:` and `pairs` one level under it; nothing when there are no pairs.
  private mutating func section(_ key: Key, _ pairs: [Pair]) {
    guard !pairs.isEmpty else { return }
    line(0, key)
    for (key, value) in pairs { line(1, key, value) }
  }

  /// `value` under `key`, as `spell` writes it, unless it's the default.
  private func changed<Value: Equatable>(
    _ key: some CodingKey, _ value: Value, _ standard: Value,
    _ spell: (Value) -> String = { "\($0)" }
  ) -> Pair? {
    value == standard ? nil : (key, spell(value))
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

  private func pairs(_ device: ProjectConfig.Device) -> [Pair] {
    typealias DeviceKey = ProjectConfig.Device.CodingKeys
    typealias IOSKey = ProjectConfig.IOSDevice.CodingKeys
    let ios = device.ios.map { ios in
      let pairs: [Pair?] = [
        (IOSKey.model, flowPlain(ios.model)), ios.os.map { (IOSKey.os, flowPlain($0)) },
      ]
      return (DeviceKey.ios, map(pairs.compactMap { $0 })) as Pair
    }
    return [
      changed(DeviceKey.locale, device.locale, ProjectConfig.Device.defaultLocale) { plain($0) },
      ios,
    ].compactMap { $0 }
  }

  private func pairs(_ defaults: ProjectConfig.Defaults) -> [Pair] {
    typealias DefaultsKey = ProjectConfig.Defaults.CodingKeys
    let standard = ProjectConfig.Defaults()
    return [
      changed(DefaultsKey.timeoutMs, defaults.timeout, standard.timeout) { "\($0.milliseconds)" },
      changed(DefaultsKey.verificationRuns, defaults.verificationRuns, standard.verificationRuns),
    ].compactMap { $0 }
  }

  private func pairs(_ evidence: ProjectConfig.Evidence) -> [Pair] {
    [
      changed(
        ProjectConfig.Evidence.CodingKeys.screenshots, evidence.screenshots,
        ProjectConfig.Evidence().screenshots, \.rawValue)
    ].compactMap { $0 }
  }

  private func pairs(_ healing: ProjectConfig.Healing) -> [Pair] {
    typealias HealingKey = ProjectConfig.Healing.CodingKeys
    typealias AutoApplyKey = ProjectConfig.AutoApply.CodingKeys
    let (autoApply, standard) = (healing.autoApply, ProjectConfig.AutoApply())
    let autoApplyPairs = [
      changed(AutoApplyKey.maxOps, autoApply.maxOps, standard.maxOps),
      changed(AutoApplyKey.allowedOps, autoApply.allowedOps, standard.allowedOps) {
        list($0.map(\.rawValue))
      },
      changed(AutoApplyKey.minConfidence, autoApply.minConfidence, standard.minConfidence),
    ].compactMap { $0 }
    return [
      changed(HealingKey.mode, healing.mode, ProjectConfig.Healing().mode, \.rawValue),
      autoApplyPairs.isEmpty ? nil : (HealingKey.autoApply, map(autoApplyPairs)),
    ].compactMap { $0 }
  }

  private mutating func write(_ interruption: ProjectConfig.Interruption) {
    typealias InterruptionKey = ProjectConfig.Interruption.CodingKeys
    item(1, InterruptionKey.title, quoted(interruption.title))
    if let buttons = interruption.buttons {
      line(2, InterruptionKey.buttons, list(buttons.map(quoted)))
    }
    line(2, InterruptionKey.press, quoted(interruption.press))
  }

  mutating func write(_ agents: ProjectConfig.Agents) {
    typealias AgentKey = ProjectConfig.Agent.CodingKeys
    typealias BudgetKey = ProjectConfig.Budget.CodingKeys
    let changed = ProjectConfig.AgentRole.allCases.filter { agents[$0] != $0.defaultAgent }
    let defaultChanged = agents.defaultProgram != .claude
    guard !changed.isEmpty || defaultChanged else { return }
    line(0, Key.agents)
    if defaultChanged {
      line(1, AnyKey(ProjectConfig.Agents.defaultKey))
      line(2, ProjectConfig.Agents.DefaultKeys.agent, agents.defaultProgram.rawValue)
    }
    for role in changed {
      let agent = agents[role]
      line(1, AnyKey(role.rawValue))
      if let program = agent.program { line(2, AgentKey.agent, program.rawValue) }
      if let model = agent.model { line(2, AgentKey.model, plain(model)) }
      if let budget = agent.budget, let standard = role.defaultBudget {
        let limits = [
          self.changed(BudgetKey.maxTurns, budget.maxTurns, standard.maxTurns),
          self.changed(BudgetKey.maxUsd, budget.maxUSD, standard.maxUSD),
          self.changed(BudgetKey.maxMinutes, budget.maxTime, standard.maxTime) {
            "\($0.components.seconds / 60)"
          },
        ].compactMap { $0 }
        if !limits.isEmpty { line(2, AgentKey.budget, map(limits)) }
      }
    }
  }
}
