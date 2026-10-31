import CrampetDevice
import CrampetDriver
import CrampetProcesses
import CrampetProjects
import Foundation
import Testing

@testable import CrampetDeviceIOS

/// `CRAMPET_E2E=1`: gates the simulator suites and those that need Xcode but no simulator.
let e2eEnabled = ProcessInfo.processInfo.environment["CRAMPET_E2E"] == "1"

/// Settings shared by the simulator (E2E) suites.
///
///     CRAMPET_E2E=1 swift test --filter DeviceIOSE2ETests
///     CRAMPET_E2E=1 CRAMPET_E2E_DEVICE_ID=<udid> swift test --filter UIDriverE2ETests
///
/// One simulator runs one XCUITest session at a time, so every simulator suite is nested in this
/// serialized suite (`extension E2E { @Suite struct … }`): Swift Testing runs suites in parallel,
/// and `.serialized` only orders a suite's own tests. Parallel runs (two worktrees, two agents)
/// each pass their own simulator with `CRAMPET_E2E_DEVICE_ID`.
@Suite(.serialized, .enabled(if: e2eEnabled))
enum E2E {
  /// The simulator: `CRAMPET_E2E_DEVICE_ID` (a UDID) if set, else an "iPhone 17".
  static let device =
    ProcessInfo.processInfo.environment["CRAMPET_E2E_DEVICE_ID"].map {
      DeviceSpec(id: DeviceID($0))
    }
    ?? DeviceSpec(model: "iPhone 17")

  static let repo = DriverBuild.compiledCheckout
  static let output = repo.appending(path: ".build/e2e", directoryHint: .isDirectory)
  static let appID = "dev.crampet.fixtures.sampleapp"

  static let fixture = repo.appending(path: "fixtures/sample-ios-app", directoryHint: .isDirectory)

  /// Builds the target the fixture's `crampet.yaml` names, as `crampet build` would, into
  /// `.build/e2e/builds` (incremental: quick when nothing changed).
  static func fixtureBuild(runner: ProcessRunner) async throws -> Build {
    let config = try ProjectConfig(
      yaml: String(contentsOf: fixture.appending(path: ".crampet/crampet.yaml"), encoding: .utf8))
    let target = try #require(config.targets.ios)
    let strategy = XcodeBuildStrategy(buildsRoot: output.appending(path: "builds"), runner: runner)
    return try await strategy.build(.ios(target), of: config.id, at: fixture, force: false)
  }

  static func fixtureApp(runner: ProcessRunner) async throws -> URL {
    try await fixtureBuild(runner: runner).artifact
  }
}

extension E2E {
  /// The driver, built once per source change into `.build/e2e/driver`, where an engine whose store
  /// is `.build/e2e` builds it too.
  static func driverBuild(runner: ProcessRunner) -> DriverBuild {
    DriverBuild(
      sourceRoot: repo, cacheRoot: output.appending(path: "driver"), runner: runner)
  }

  /// A driver process for `device`, logging to `.build/e2e/<log>`.
  static func driverProcess(
    _ product: DriverBuild.Product, device: DeviceID, log: String, runner: ProcessRunner
  ) -> DriverProcess {
    DriverProcess(
      xctestrun: product.xctestrun, device: device, log: output.appending(path: log),
      runner: runner)
  }
}

extension E2E {
  /// Boots the device, applies `settings`, installs (first uninstalling with `reinstall`) and
  /// launches the fixture app, starts the driver, waits for the foreground, and runs `body`.
  static func withFixture(
    arguments: [String], reinstall: Bool = false, settings: DeviceSettings? = nil,
    test: String = #function, _ body: (DriverClient, DeviceID) async throws -> Void
  ) async throws {
    let runner = ProcessRunner()
    let lifecycle = SimctlLifecycle(runner: runner)
    let device = try await lifecycle.boot(E2E.device).id
    if let settings { try await lifecycle.prepare(device, settings: settings) }
    let product = try await E2E.driverBuild(runner: runner).build()
    if reinstall { try? await lifecycle.uninstall(E2E.appID, on: device) }
    try await lifecycle.install(E2E.fixtureApp(runner: runner), on: device)
    try await lifecycle.launch(E2E.appID, on: device, arguments: arguments, environment: [:])

    let log = "driver-\(test.prefix { $0 != "(" }).log"
    try await E2E.driverProcess(product, device: device, log: log, runner: runner).run {
      client in
      let foreground = try await waitUntil(within: .seconds(10)) {
        try await client.send(.appState, AppPayload(appId: E2E.appID)).state == .foreground
      }
      #expect(foreground, "the fixture app didn't reach the foreground")
      try await body(client, device)
    }
  }
}

extension DriverClient {
  /// Acts on the fixture app's element matching `query`.
  func act(
    _ action: ActPayload.Action, on query: CrampetDriver.ElementQuery, timeoutMs: Int = 5000
  ) async throws {
    _ = try await send(
      .act,
      ActPayload(
        appId: E2E.appID, target: .element(query: query, expectedFrame: nil),
        action: action, timeoutMs: timeoutMs))
  }
}

extension DriverProcess {
  /// Starts the driver, runs `body` with its client, and stops the driver whether or not `body`
  /// throws.
  func run<T>(
    isolation: isolated (any Actor)? = #isolation, _ body: (DriverClient) async throws -> T
  ) async throws -> T {
    let client = try await start()
    do {
      let value = try await body(client)
      await stop()
      return value
    } catch {
      await stop()
      throw error
    }
  }
}
