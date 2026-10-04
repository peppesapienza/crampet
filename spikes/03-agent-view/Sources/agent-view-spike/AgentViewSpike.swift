import CrampetDevice
import CrampetDeviceIOS
import CrampetDriver
import CrampetProcesses
import Foundation

// The spike drives CrampetDriver's wire types directly; CrampetDevice has its own platform-neutral
// ElementQuery and ElementAction since S5.
typealias ElementQuery = CrampetDriver.ElementQuery
typealias ElementAction = CrampetDriver.ElementAction

/// Spike S3: snapshot → agent view. Walks the fixture app through six screens, normalises each
/// snapshot, renders the agent view and compares its size with the raw driver JSON. Writes each
/// view to `.build/spike-03/<screen>.txt`, the raw tree to `<screen>.json` and a Markdown report.
@main
@MainActor
struct AgentViewSpike {
  static let repo = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
  static let output = repo.appending(path: ".build/spike-03", directoryHint: .isDirectory)
  static let appID = "dev.crampet.fixtures.sampleapp"

  static let screenNames = [
    "welcome", "sign-in", "home", "pay", "card-explainer", "single-use-card",
  ]

  static func main() async throws {
    let arguments = CommandLine.arguments
    let runner = ProcessRunner()
    if !arguments.contains("--count-only") {
      let deviceName = arguments.firstIndex(of: "--device-name").map { arguments[$0 + 1] }
      try await capture(deviceName: deviceName ?? "iPhone 17", runner: runner)
    }

    narrate("▸ Counting tokens")
    let tokens = await TokenCounter.make(runner: runner)
    var measurements: [Measurement] = []
    for name in screenNames {
      guard let measurement = try await Measurement(name, in: output, tokens: tokens) else {
        continue
      }
      narrate(
        "  → \(name): \(measurement.rawNodes) nodes → \(measurement.shownLines) lines, "
          + "\(measurement.viewTokens) tokens (raw JSON \(measurement.rawJSONTokens))")
      measurements.append(measurement)
    }
    let report = Measurement.report(measurements, method: tokens.method)
    try report.write(to: output.appending(path: "report.md"), atomically: true, encoding: .utf8)
    print(report)
  }

  /// Walks the fixture through the screens, saving each one's agent view and raw tree.
  private static func capture(deviceName: String, runner: ProcessRunner) async throws {
    let lifecycle = SimctlLifecycle(runner: runner)
    let device = try await lifecycle.boot(DeviceSpec(name: deviceName))
    try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)

    narrate("▸ Building fixture app and driver")
    let app = try await buildFixture(device: device, runner: runner)
    let product = try await DriverBuild(
      sourceRoot: repo, cacheRoot: repo.appending(path: ".build/spike-01/drivers"), runner: runner
    ).build()
    try? await lifecycle.uninstall(appID, on: device)
    try await lifecycle.install(app, on: device)

    narrate("▸ Starting driver")
    let driver = DriverProcess(
      xctestrun: product.xctestrun, device: device,
      log: output.appending(path: "driver.log"), runner: runner)
    var screens = Screens(client: try await driver.start())
    do {
      try await walk(&screens, lifecycle: lifecycle, device: device)
    } catch {
      await driver.stop()
      throw error
    }
    await driver.stop()
  }

  private static func walk(
    _ screens: inout Screens, lifecycle: SimctlLifecycle<ProcessRunner>, device: DeviceID
  ) async throws {

    let animationsOff = ["-crampetDisableAnimations"]
    try await lifecycle.launch(appID, on: device, arguments: animationsOff, environment: [:])
    try await screens.capture("welcome", waitingFor: .identifier("welcome.signIn"))
    try await screens.tap(.identifier("welcome.signIn"))
    try await screens.capture("sign-in", waitingFor: .identifier("signIn.email"))

    try await lifecycle.launch(
      appID, on: device, arguments: ["-crampetSkipLogin"] + animationsOff, environment: [:])
    try await screens.capture("home", waitingFor: .identifier("home.greeting"))
    try await screens.tap(.label("Pay").type(.button))
    try await screens.capture("pay", waitingFor: .identifier("tab.pay"))
    let card = ElementQuery.label("Single-use card").type(.button)
    try await screens.act(.scrollIntoView, card, timeoutMs: 15_000)
    try await screens.tap(card)
    try await screens.capture("card-explainer", waitingFor: .label("Got it").type(.button))
    try await screens.tap(.label("Got it").type(.button))
    try await screens.capture("single-use-card", waitingFor: .identifier("suc.generate"))
  }

  nonisolated static func narrate(_ message: String) {
    FileHandle.standardError.write(Data("\(message)\n".utf8))
  }

  private static func buildFixture(device: DeviceID, runner: ProcessRunner) async throws -> URL {
    let derivedData = repo.appending(path: ".build/spike-01/dd-fixture")
    _ = try await runner.run(
      .xcrun([
        "xcodebuild", "build", "-quiet",
        "-project", repo.appending(path: "fixtures/sample-ios-app/SampleApp.xcodeproj").path,
        "-scheme", "SampleApp",
        "-destination", "id=\(device.rawValue)",
        "-derivedDataPath", derivedData.path,
      ]),
      timeout: .seconds(900))
    return derivedData.appending(path: "Build/Products/Debug-iphonesimulator/SampleApp.app")
  }
}

/// Captures screens: the agent view to `<name>.txt`, the raw tree to `<name>.json`.
@MainActor
struct Screens {
  let client: DriverClient
  private var generation = 0

  init(client: DriverClient) {
    self.client = client
  }

  func tap(_ query: ElementQuery) async throws {
    try await act(.tap, query)
  }

  func act(_ action: ElementAction, _ query: ElementQuery, timeoutMs: Int = 5000) async throws {
    _ = try await client.send(
      .act,
      ActPayload(
        appId: AgentViewSpike.appID, target: .element(query: query, expectedFrame: nil),
        action: action, timeoutMs: timeoutMs))
  }

  /// Waits for `query`, lets the screen settle, then saves its agent view and raw tree.
  mutating func capture(_ name: String, waitingFor query: ElementQuery) async throws {
    let deadline = ContinuousClock.now + .seconds(10)
    while try await !client.send(.snapshot, SnapshotPayload(appId: AgentViewSpike.appID)).app
      .contains(query)
    {
      guard ContinuousClock.now < deadline else { throw SpikeError("\(name): no \(query)") }
      try await Task.sleep(for: .milliseconds(200))
    }
    try await Task.sleep(for: .milliseconds(500))

    generation += 1
    let view = try await client.snapshot(of: AgentViewSpike.appID, generation: generation)
      .agentView().description
    let raw = try await client.send(.snapshot, SnapshotPayload(appId: AgentViewSpike.appID))
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    let output = AgentViewSpike.output
    try view.write(to: output.appending(path: "\(name).txt"), atomically: true, encoding: .utf8)
    try encoder.encode(raw).write(to: output.appending(path: "\(name).json"))
    AgentViewSpike.narrate("  → captured \(name)")
  }
}

/// One screen's sizes, read back from its saved files.
struct Measurement {
  let name: String
  let view: String
  let rawNodes: Int
  let shownLines: Int
  let rawJSONCharacters: Int
  let rawJSONTokens: Int
  let viewTokens: Int

  /// `nil` when the screen wasn't captured.
  init?(_ name: String, in directory: URL, tokens: TokenCounter) async throws {
    guard
      let view = try? String(
        contentsOf: directory.appending(path: "\(name).txt"), encoding: .utf8),
      let json = try? Data(contentsOf: directory.appending(path: "\(name).json"))
    else { return nil }
    let raw = try JSONDecoder().decode(RawSnapshot.self, from: json)
    let jsonText = String(decoding: json, as: UTF8.self)
    self.name = name
    self.view = view
    rawNodes = raw.app.count + raw.system.map(\.count).reduce(0, +)
    shownLines = view.split(separator: "\n").count - 1  // minus the header
    rawJSONCharacters = jsonText.count
    rawJSONTokens = try await tokens.count(jsonText)
    viewTokens = try await tokens.count(view)
  }

  static func report(_ measurements: [Measurement], method: String) -> String {
    var lines = [
      "# Spike S3: agent view\n",
      "Tokens: \(method).\n",
      "| Screen | Raw nodes | Lines shown | Raw JSON chars | View chars | Raw JSON tokens | View tokens |",
      "|---|---|---|---|---|---|---|",
    ]
    for m in measurements {
      lines.append(
        "| \(m.name) | \(m.rawNodes) | \(m.shownLines) | \(m.rawJSONCharacters) | "
          + "\(m.view.count) | \(m.rawJSONTokens) | \(m.viewTokens) |")
    }
    for m in measurements {
      lines.append("\n## \(m.name)\n\n```\n\(m.view)\n```")
    }
    return lines.joined(separator: "\n") + "\n"
  }
}

/// Counts tokens the way our agents spend them: through Claude Code (`claude -p`, ADR-0007),
/// as the input-token difference between the text and an almost empty prompt. `--bare` when
/// `ANTHROPIC_API_KEY` is set (as Crampet runs it), otherwise the CLI's own login. Falls back to
/// estimating characters ÷ 2 when the CLI can't answer.
struct TokenCounter {
  let method: String
  private let runner: ProcessRunner?
  private let baseline: Int

  static func make(runner: ProcessRunner) async -> TokenCounter {
    do {
      let baseline = try await inputTokens(".", runner: runner)
      return TokenCounter(
        method: "Claude Code (`claude -p`, Sonnet)", runner: runner, baseline: baseline)
    } catch {
      AgentViewSpike.narrate("  ! claude -p unavailable (\(error)); estimating characters ÷ 2")
      return TokenCounter(
        method: "estimated, characters ÷ 2 (claude -p unavailable)", runner: nil, baseline: 0)
    }
  }

  func count(_ text: String) async throws -> Int {
    guard let runner else { return (text.count + 1) / 2 }
    return try await Self.inputTokens(text, runner: runner) - baseline
  }

  /// All input tokens of a one-turn, tool-less `claude -p` call: fresh, cache writes and reads.
  private static func inputTokens(_ prompt: String, runner: ProcessRunner) async throws -> Int {
    var arguments = [
      "claude", "-p", prompt, "--output-format", "json", "--model", "sonnet",
      "--system-prompt", "Reply with OK.", "--tools", "", "--strict-mcp-config",
      "--setting-sources", "", "--disable-slash-commands", "--no-session-persistence",
    ]
    if ProcessInfo.processInfo.environment["ANTHROPIC_API_KEY"] != nil {
      arguments.insert("--bare", at: 1)
    }
    let output = try await runner.run(
      ProcessCommand(URL(filePath: "/usr/bin/env"), arguments), timeout: .seconds(120),
      check: false)
    guard
      let object = try? JSONSerialization.jsonObject(with: output.stdout) as? [String: Any],
      object["is_error"] as? Bool == false,
      let usage = object["usage"] as? [String: Any]
    else {
      let detail = output.stdoutText.isEmpty ? output.stderrText : output.stdoutText
      throw SpikeError(String(detail.prefix(200)))
    }
    return ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"]
      .compactMap { usage[$0] as? Int }.reduce(0, +)
  }
}

struct SpikeError: Error, CustomStringConvertible {
  let description: String
  init(_ description: String) { self.description = description }
}

extension RawNode {
  var count: Int { 1 + children.map(\.count).reduce(0, +) }

  func contains(_ query: ElementQuery) -> Bool {
    let matches =
      (query.elementType.map { $0 == elementType } ?? true)
      && (query.identifier.map { $0 == identifier } ?? true)
      && (query.label.map { $0 == label } ?? true)
    return matches || children.contains { $0.contains(query) }
  }
}
