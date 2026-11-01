import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetProjects

/// A config that sets every key to something other than its default, in canonical form.
private let fullConfig = """
  crampet: 0
  project:
    id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301
  targets:
    ios:
      workspace: App/App.xcworkspace
      scheme: App Staging
      configuration: Release
      bundleId: com.example.app.staging
  device:
    locale: de_DE
    ios: { model: iPhone 17 Pro, os: "27.0" }
  environments:
    local: {}
    staging: { vars: [TEST_USER_EMAIL], secrets: [TEST_USER_PASSWORD, CARD_PIN] }
  defaults:
    timeoutMs: 15000
    verificationRuns: 5
  interruptions:
    - title: "Enjoying App?"
      buttons: ["Not Now", "Rate"]
      press: "Not Now"
    - title: "New: dark mode"
      press: "OK"
  evidence:
    screenshots: every-step
  healing:
    mode: auto
    autoApply: { maxOps: 3, allowedOps: [selector, fallback, override], minConfidence: 0.95 }
  agents:
    planner:
      agent: claude
      model: haiku
    operator:
      model: claude-sonnet-5-5
      budget: { maxTurns: 100, maxUsd: 7.5, maxMinutes: 30 }
    healer:
      budget: { maxUsd: 1.5 }
  dangerousLabels: ["Delete account", "Pay now"]

  """

/// The least a config can say.
private let minimalConfig = """
  crampet: 0
  project:
    id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301
  targets:
    ios:
      project: App.xcodeproj
      scheme: App
      bundleId: com.example.app

  """

/// The two lines every config starts with.
private let header = "crampet: 0\nproject:\n  id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301\n"

/// Invalid configs, and what the error says, naming the place.
private let refusals: [(yaml: String, message: String)] = [
  // Strictness (D17)
  (minimalConfig + "timeout: 5", "crampet.yaml:9:1: Unknown key `timeout` in the config"),
  (
    // `os` replaced `runtime` (#199).
    minimalConfig + "device:\n  ios: { model: iPhone 17, runtime: \"27\" }",
    "crampet.yaml:10:28: Unknown key `runtime` in an iOS device"
  ),
  (
    minimalConfig.replacing("scheme: App", with: "scheme: App\n    sdk: iphoneos"),
    "crampet.yaml:8:5: Unknown key `sdk` in an iOS target"
  ),
  (
    minimalConfig + "targets: {}",
    "`targets` appears twice in the same mapping"
  ),
  (
    header + "targets:\n  android: { module: app }",
    "crampet.yaml:5:3: `android` isn't supported yet"
  ),
  ("crampet: 1\ntargets: {}", "crampet.yaml:1:10: This Crampet reads config format 0, not 1"),
  (minimalConfig + "evidence: { screenshots: always }", "`always` isn't a screenshots setting"),
  (minimalConfig + "healing: { mode: yes }", "crampet.yaml:9:18: `yes` isn't a heal mode"),
  (
    minimalConfig + "healing:\n  autoApply: { allowedOps: [selector, rewrite] }",
    "crampet.yaml:10:39: `rewrite` isn't a heal change"
  ),
  (minimalConfig + "agents:\n  surgeon: {}", "crampet.yaml:10:3: `surgeon` isn't an agent role"),
  (
    minimalConfig + "agents:\n  triage: { agent: codex }",
    "crampet.yaml:10:20: `codex` isn't an agent"
  ),
  (
    minimalConfig + "agents:\n  default: { model: opus }",
    "crampet.yaml:10:14: Unknown key `model` in the agents' default"
  ),
  (
    minimalConfig + "agents:\n  operator: { budget: { maxDollars: 3 } }",
    "crampet.yaml:10:25: Unknown key `maxDollars` in a budget"
  ),
  (
    minimalConfig + "defaults: { timeoutMs: soon }",
    "crampet.yaml:9:24: Expected a whole number, found text `soon`"
  ),
  (
    minimalConfig + "interruptions: { title: Rate }",
    "crampet.yaml:9:16: Expected a list, found a mapping"
  ),
  (header, "`targets` is missing"),
  ("crampet: 0\ntargets: {}", "crampet.yaml:1:1: `project` is missing"),
  (header + "  name: App", "crampet.yaml:4:3: Unknown key `name` in project"),
  (
    "crampet: 0\nproject: { id: my-app }", "crampet.yaml:2:16: `my-app` isn't a UUID"
  ),
  ("", "crampet.yaml: The crampet.yaml file is empty"),
  (
    minimalConfig + "environments:\n  staging/eu: {}",
    "crampet.yaml:10:3: `staging/eu` isn't an environment name"
  ),
  (
    minimalConfig + "environments:\n  staging: { vars: [API-HOST] }",
    "crampet.yaml:10:12: `API-HOST` isn't a variable name"
  ),
  (
    minimalConfig + "environments:\n  staging: { vars: [PIN], secrets: [PIN] }",
    "crampet.yaml:10:12: `PIN` is both a variable and a secret"
  ),
  // Invariants
  (header + "targets: {}", "crampet.yaml:4:10: `targets` names no platform"),
  (
    minimalConfig.replacing("project: App.xcodeproj", with: "scheme: App"),
    "`scheme` appears twice"
  ),
  (
    minimalConfig.replacing("project: App.xcodeproj", with: "workspace: A\n    project: B"),
    "crampet.yaml:6:5: An iOS target needs exactly one of `project`, `workspace`"
  ),
  (
    minimalConfig + "interruptions:\n  - title: Rate\n    buttons: [Later]\n    press: Rate",
    "crampet.yaml:12:12: `Rate` isn't one of the prompt's buttons (Later)"
  ),
  (minimalConfig + "defaults: { verificationRuns: 0 }", "at least one verification run"),
  (minimalConfig + "defaults: { timeoutMs: 0 }", "The timeout must be positive"),
  (
    minimalConfig + "healing: { autoApply: { minConfidence: 2 } }",
    "`minConfidence` must be between 0 and 1"
  ),
  (
    minimalConfig + "agents:\n  operator: { budget: { maxTurns: 0 } }",
    "A budget's limits must be positive"
  ),
  (
    minimalConfig + "agents:\n  triage: { budget: { maxUsd: 1 } }",
    "crampet.yaml:10:21: The triage is a single call; it has no budget"
  ),
]

struct ProjectConfigTests {
  @Test func readsEveryKey() throws {
    let config = try ProjectConfig(yaml: fullConfig)

    let ios = try #require(config.targets.ios)
    #expect(ios.container == .workspace("App/App.xcworkspace"))
    #expect(ios.scheme == "App Staging")
    #expect(ios.configuration == "Release")
    #expect(ios.bundleID == "com.example.app.staging")
    #expect(config.targets.platforms == [.ios])

    #expect(config.device.locale == "de_DE")
    #expect(config.device.ios == ProjectConfig.IOSDevice(model: "iPhone 17 Pro", os: "27.0"))

    #expect(config.environments["local"]?.secrets == [])
    #expect(config.environments["staging"]?.vars == ["TEST_USER_EMAIL"])
    #expect(config.environments["staging"]?.secrets == ["TEST_USER_PASSWORD", "CARD_PIN"])

    #expect(config.defaults.timeout == .milliseconds(15000))
    #expect(config.defaults.verificationRuns == 5)

    #expect(
      config.interruptions == [
        try ProjectConfig.Interruption(
          title: "Enjoying App?", buttons: ["Not Now", "Rate"], press: "Not Now"),
        try ProjectConfig.Interruption(title: "New: dark mode", press: "OK"),
      ])
    #expect(config.evidence.screenshots == .everyStep)

    #expect(config.healing.mode == .auto)
    #expect(config.healing.autoApply.maxOps == 3)
    #expect(config.healing.autoApply.allowedOps == [.selector, .fallback, .override])
    #expect(config.healing.autoApply.minConfidence == 0.95)

    #expect(
      config.agents[.planner]
        == (try ProjectConfig.Agent(role: .planner, program: .claude, model: "haiku")))
    #expect(config.agents.program(for: .operator) == .claude)
    #expect(config.agents[.operator].model == "claude-sonnet-5-5")
    #expect(
      config.agents[.operator].budget
        == (try ProjectConfig.Budget(maxTurns: 100, maxUSD: 7.5, maxTime: .seconds(30 * 60))))
    // A budget that sets one limit keeps the role's others (Q10).
    #expect(
      config.agents[.healer].budget
        == (try ProjectConfig.Budget(maxTurns: 40, maxUSD: 1.5, maxTime: .seconds(10 * 60))))
    #expect(config.agents[.triage] == ProjectConfig.AgentRole.triage.defaultAgent)

    #expect(config.dangerousLabels == ["Delete account", "Pay now"])
  }

  @Test(arguments: [fullConfig, minimalConfig])
  func roundTrips(_ text: String) throws {
    let config = try ProjectConfig(yaml: text)

    #expect(config.yaml == text)
    #expect(try ProjectConfig(yaml: config.yaml) == config)
  }

  /// Defaults match the owner's decisions.
  @Test func defaultsMatchTheDecisions() throws {
    let config = try ProjectConfig(yaml: minimalConfig)

    #expect(config.targets.ios?.configuration == "Debug")
    #expect(config.device.locale == "en_US")  // D29
    #expect(config.device.ios == nil)
    #expect(config.environments.isEmpty)
    #expect(config.defaults.timeout == .seconds(10))  // D14
    #expect(config.defaults.verificationRuns == 3)
    #expect(config.interruptions.isEmpty)
    #expect(config.evidence.screenshots == .divergence)  // D26
    #expect(config.healing.mode == .propose)  // Q5
    #expect(config.healing.autoApply.maxOps == 2)
    #expect(config.healing.autoApply.allowedOps == [.selector, .fallback, .waitFor])
    #expect(config.healing.autoApply.minConfidence == 0.9)
    // Q10
    let authoring = try #require(config.agents[.operator].budget)
    #expect(authoring.maxTurns == 80)
    #expect(authoring.maxUSD == 5)
    #expect(authoring.maxTime == .seconds(20 * 60))
    let heal = try #require(config.agents[.healer].budget)
    #expect(heal.maxTurns == 40)
    #expect(heal.maxUSD == 2)
    #expect(heal.maxTime == .seconds(10 * 60))
    for role in [ProjectConfig.AgentRole.planner, .synthesizer, .triage] {
      #expect(config.agents[role].model == nil)
      #expect(config.agents[role].budget == nil)
    }
    #expect(config.dangerousLabels.isEmpty)
  }

  /// Saying a default is the same config as leaving it out, and the writer leaves it out.
  @Test func writesDefaultsAsNothing() throws {
    let explicit = try ProjectConfig(
      yaml: minimalConfig + """
        device: { locale: en_US }
        defaults: { timeoutMs: 10000, verificationRuns: 3 }
        evidence: { screenshots: divergence }
        healing: { mode: propose, autoApply: { maxOps: 2 } }
        agents:
          default: { agent: claude }
          operator: { budget: { maxTurns: 80 } }
          triage: {}

        """)

    #expect(explicit == (try ProjectConfig(yaml: minimalConfig)))
    #expect(explicit.yaml == minimalConfig)
  }

  @Test func readsTheFixtureConfig() throws {
    let url = URL(filePath: #filePath)
      .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
      .deletingLastPathComponent().deletingLastPathComponent()
      .appending(path: "fixtures/sample-ios-app/.crampet/crampet.yaml")
    let text = try String(contentsOf: url, encoding: .utf8)
    let config = try ProjectConfig(yaml: text, source: url.path)

    #expect(config.targets.ios?.bundleID == "dev.crampet.fixtures.sampleapp")
    #expect(config.device.ios?.model == "iPhone 17")
    #expect(try config.environment(named: "local").vars == ["TEST_USER_EMAIL"])
    #expect(try config.environment(named: "local").secrets == ["TEST_USER_PASSWORD"])
    #expect(config.yaml == text)
  }

  /// Each invalid config is refused with `CONFIG_INVALID` and a message naming the place.
  @Test(arguments: refusals)
  func refuses(_ yaml: String, _ message: String) {
    do {
      _ = try ProjectConfig(yaml: yaml)
      Issue.record("Read an invalid config; expected: \(message)")
    } catch let error as CrampetError {
      #expect(error.code == .configInvalid)
      #expect(error.message.contains(message), "\(error.message)")
    } catch {
      Issue.record("Unexpected error \(error)")
    }
  }

  @Test func selectsOnlyAnEnvironmentTheConfigDeclares() throws {
    let config = try ProjectConfig(
      yaml: minimalConfig + "environments:\n  local: {}\n  staging: { secrets: [PIN] }\n")

    #expect(try config.environment(named: "staging").secrets == ["PIN"])
    #expect {
      try config.environment(named: "stagign")
    } throws: { error in
      let error = error as? CrampetError
      return error?.code == .invalidArguments
        && error?.message == "No environment `stagign` in crampet.yaml"
        && error?.hint == "Use one of: local, staging"
    }
  }

  @Test func namesTheSourceFile() {
    #expect {
      try ProjectConfig(yaml: minimalConfig + "nope: 1", source: ".crampet/crampet.yaml")
    } throws: { error in
      (error as? CrampetError)?.message.hasPrefix(".crampet/crampet.yaml:9:1:") == true
    }
  }
}

/// Settings changes one role's agent and model (#197).
struct AgentsSettingTests {
  @Test func settingARoleKeepsItsBudgetAndTheOthers() throws {
    let budget = try ProjectConfig.Budget(maxTurns: 10, maxUSD: 1, maxTime: .seconds(60))
    let agents = ProjectConfig.Agents([
      .operator: try .init(role: .operator, model: "haiku", budget: budget),
      .planner: try .init(role: .planner, model: "opus"),
    ])

    let changed = agents.setting(.operator, program: .claude, model: "claude-opus-5-5")
    #expect(changed[.operator].model == "claude-opus-5-5")
    #expect(changed[.operator].program == .claude)
    #expect(changed[.operator].budget == budget)
    #expect(changed[.planner].model == "opus")

    let reset = changed.setting(.planner, program: nil, model: nil)
    #expect(reset[.planner] == ProjectConfig.AgentRole.planner.defaultAgent)
  }

  @Test func yamlIsTheAgentsSectionAlone() {
    #expect(ProjectConfig.Agents().yaml.isEmpty)

    let agents = ProjectConfig.Agents().setting(.triage, program: nil, model: "opus")
    #expect(agents.yaml == "agents:\n  triage:\n    model: opus\n")
  }
}
