import CrampetAgents
import CrampetDevice
import CrampetDeviceIOS
import CrampetDriver
import CrampetPrimitives
import CrampetProcesses
import Foundation

/// Spike S5: the Operator completes "sign in and open Settings" on the fixture app through
/// Crampet's real device tools. Each run reinstalls the app, so every run starts signed out on
/// Welcome. Writes `.build/spike-05/report.md`. See docs/spikes/05-agent-loop.md.
@main
struct AgentLoopSpike {
  static let repo = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
  static let output = repo.appending(path: ".build/spike-05", directoryHint: .isDirectory)
  static let appID = "dev.crampet.fixtures.sampleapp"
  static let task =
    "Sign in with the email qa@example.com and the password hunter2, then open the Settings tab."

  static func main() async throws {
    let options = Options(CommandLine.arguments)
    let runner = ProcessRunner()

    guard let backend = try await Self.backend(userConfig: options.userConfig) else { return }
    try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)

    let lifecycle = SimctlLifecycle(runner: runner)
    let device = try await lifecycle.boot(DeviceSpec(name: options.deviceName))
    narrate("▸ Simulator \(options.deviceName) (\(device))")
    if !options.headless, let viewer = try await Xcode.current(runner: runner).deviceViewerApp() {
      _ = try? await runner.run(
        ProcessCommand(
          URL(filePath: "/usr/bin/open"),
          [viewer.path, "--args", "-CurrentDeviceUDID", device.rawValue]))
    }

    narrate("▸ Building the fixture app and the driver")
    let app = try await buildFixture(device: device, runner: runner)
    let product = try await DriverBuild(
      sourceRoot: repo, cacheRoot: repo.appending(path: ".build/spike-01/drivers"), runner: runner
    ).build()
    let driver = DriverProcess(
      xctestrun: product.xctestrun, device: device, log: output.appending(path: "driver.log"),
      runner: runner)
    let client = try await driver.start()

    var runs: [RunResult] = []
    for number in 1...options.runs {
      narrate("▸ Run \(number)/\(options.runs) (\(options.model))")
      try? await lifecycle.uninstall(appID, on: device)  // signed out, fresh state
      try await lifecycle.install(app, on: device)
      try await lifecycle.launch(
        appID, on: device, arguments: ["-crampetTestMode", "-crampetDisableAnimations"],
        environment: [:])
      try await waitForForeground(client)
      let run = try await OperatorRun(
        number: number, client: client, backend: backend, model: options.model, output: output
      ).run()
      narrate("  \(run.oneLine)")
      runs.append(run)
      if let claude = run.claude, claude.isError, run.toolCalls.isEmpty {
        narrate("✘ Claude Code failed before any tool call: \(claude.text ?? "?"). Stopping.")
        break
      }
    }
    await driver.stop()

    let report = RunResult.report(runs, model: options.model, task: task)
    try report.write(to: output.appending(path: "report.md"), atomically: true, encoding: .utf8)
    print(report)
  }

  /// The Claude Code backend: an API key if set, else the Claude login of Crampet's config
  /// directory (or, with `userConfig`, of the user's own `~/.claude`); `nil` (after saying how to
  /// sign in) when there's neither.
  static func backend(userConfig: Bool) async throws -> ClaudeCodeCLI? {
    guard let executable = ClaudeCodeCLI.Configuration.findExecutable() else {
      narrate("✘ claude not found")
      return nil
    }
    let key = ProcessInfo.processInfo.environment["ANTHROPIC_API_KEY"]
    let backend = ClaudeCodeCLI(
      configuration: ClaudeCodeCLI.Configuration(
        executable: executable,
        configDirectory: userConfig ? nil : ClaudeCodeCLI.Configuration.defaultConfigDirectory,
        authentication: key.map { .apiKey($0) } ?? .claudeLogin))
    if key == nil {
      let login = try await backend.loginStatus()
      guard login.isLoggedIn else {
        narrate(
          "✘ No ANTHROPIC_API_KEY and no Claude login. Sign in once, then run again:\n    "
            + backend.configuration.loginCommand)
        return nil
      }
      narrate(
        "▸ Using the \(login.method?.rawValue ?? "unknown") login of "
          + (userConfig
            ? "your own ~/.claude (plugins, hooks and CLAUDE.md apply)"
            : "Crampet's config directory"))
    }
    return backend
  }

  /// `simctl launch` returns before XCTest sees the app in the foreground.
  static func waitForForeground(_ client: DriverClient) async throws {
    let deadline = ContinuousClock.now + .seconds(15)
    while try await client.send(.appState, AppPayload(appId: appID)).state != .foreground {
      guard ContinuousClock.now < deadline else {
        throw CrampetError(code: .appNotRunning, message: "The fixture didn't reach the foreground")
      }
      try await Task.sleep(for: .milliseconds(250))
    }
  }

  static func buildFixture(device: DeviceID, runner: ProcessRunner) async throws -> URL {
    let derivedData = output.appending(path: "dd-fixture")
    _ = try await runner.run(
      .xcrun([
        "xcodebuild", "build", "-quiet",
        "-project", repo.appending(path: "fixtures/sample-ios-app/SampleApp.xcodeproj").path,
        "-scheme", "SampleApp", "-destination", "id=\(device.rawValue)",
        "-derivedDataPath", derivedData.path,
      ]),
      timeout: .seconds(900))
    return derivedData.appending(path: "Build/Products/Debug-iphonesimulator/SampleApp.app")
  }
}

struct Options {
  let deviceName: String
  let model: String
  let runs: Int
  let headless: Bool
  /// Run on the user's own `~/.claude` instead of Crampet's config directory.
  let userConfig: Bool

  init(_ arguments: [String]) {
    func value(_ flag: String) -> String? {
      guard let index = arguments.firstIndex(of: flag), arguments.indices.contains(index + 1)
      else { return nil }
      return arguments[index + 1]
    }
    deviceName = value("--device-name") ?? "iPhone 17"
    model = value("--model") ?? AgentRole.operator.defaultModel.rawValue
    runs = value("--runs").flatMap(Int.init) ?? 5
    headless = arguments.contains("--headless")
    userConfig = arguments.contains("--user-config")
  }
}

func narrate(_ line: String) {
  FileHandle.standardError.write(Data((line + "\n").utf8))
}
