import CrampetDevice
import CrampetDriver
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

/// The whole host-side iOS stack against a real simulator: boot, build + cache the driver, install
/// and launch the fixture app, start the driver, snapshot, stop. Takes minutes on a cold cache.
///
///     CRAMPET_E2E=1 swift test --filter DeviceIOSE2ETests
// Serialized: each test runs its own driver, and one simulator runs one XCUITest session at a time.
@Suite(.serialized, .enabled(if: ProcessInfo.processInfo.environment["CRAMPET_E2E"] == "1"))
struct DeviceIOSE2ETests {
  static let repo = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
  static let output = repo.appending(path: ".build/e2e", directoryHint: .isDirectory)
  static let appID = "dev.crampet.fixtures.sampleapp"

  @Test(.timeLimit(.minutes(30)))
  func driverServesTheFixtureApp() async throws {
    let clock = ContinuousClock()
    let runner = ProcessRunner()
    let lifecycle = SimctlLifecycle(runner: runner)

    var start = clock.now
    let device = try await lifecycle.boot(DeviceSpec(name: "iPhone 17"))
    print("▸ Booted \(device) in \(clock.now - start)")

    start = clock.now
    let driverBuild = DriverBuild(
      sourceRoot: Self.repo, cacheRoot: Self.output.appending(path: "drivers"), runner: runner)
    let product = try await driverBuild.build()
    print(
      "▸ Driver build (\(product.wasCached ? "cached" : "cold"), key \(product.cacheKey)) "
        + "in \(clock.now - start)")

    start = clock.now
    let app = try await fixtureApp(device: device, runner: runner)
    try await lifecycle.install(app, on: device)
    try await lifecycle.launch(
      Self.appID, on: device, arguments: ["-crampetSkipLogin"], environment: [:])
    print("▸ Fixture app installed and launched in \(clock.now - start)")

    start = clock.now
    let driver = DriverProcess(
      xctestrun: product.xctestrun, device: device,
      log: Self.output.appending(path: "driver.log"), runner: runner)
    let client = try await driver.start()
    print("▸ Driver cold start (launch → healthy) in \(clock.now - start)")
    #expect(await driver.state == .ready)

    do {
      let health = try await client.send(.health)
      #expect(health.protocolVersion == DriverCommands.version)
      #expect(health.platform == .ios)
      #expect(
        Set(["/v1/health", "/v1/snapshot", "/v1/act"]).isSubset(of: health.supportedCommands))
      #expect(await driver.health?.supportedCommands == health.supportedCommands)

      // The app may still be drawing its first screen.
      let deadline = clock.now + .seconds(15)
      var found = false
      while !found, clock.now < deadline {
        let snapshot = try await client.send(.snapshot, SnapshotPayload(appId: Self.appID))
        found = snapshot.app.contains { $0.identifier == "home.greeting" }
        if !found { try await Task.sleep(for: .milliseconds(250)) }
      }
      #expect(found, "home.greeting in the snapshot")
    } catch {
      await driver.stop()
      throw error
    }

    start = clock.now
    await driver.stop()
    print("▸ Driver stopped in \(clock.now - start)")
    #expect(await driver.state == .stopped)
  }

  /// Settings, permissions, video, app logs and crash reports on a real simulator. The fixture's
  /// `bug-crash-settings` variant crashes (Swift `fatalError`) when Settings › About opens.
  @Test(.timeLimit(.minutes(30)))
  func simctlCollectsEvidence() async throws {
    let clock = ContinuousClock()
    let runner = ProcessRunner()
    let lifecycle = SimctlLifecycle(runner: runner)
    let device = try await lifecycle.boot(DeviceSpec(name: "iPhone 17"))
    let product = try await DriverBuild(
      sourceRoot: Self.repo, cacheRoot: Self.output.appending(path: "drivers"), runner: runner
    ).build()
    try? await lifecycle.uninstall(Self.appID, on: device)
    try await lifecycle.install(try await fixtureApp(device: device, runner: runner), on: device)

    // Settings: read back through simctl itself.
    try await lifecycle.prepare(device, settings: .standard)
    let statusBar = try await runner.run(.xcrun(["simctl", "status_bar", device.rawValue, "list"]))
    #expect(statusBar.stdoutText.contains("Time: 9:41"))
    let appearance = try await runner.run(
      .xcrun(["simctl", "ui", device.rawValue, "appearance"]))
    #expect(appearance.stdoutText.trimmingCharacters(in: .whitespacesAndNewlines) == "light")
    try await lifecycle.setPermission(.photos, .granted, appID: Self.appID, on: device)
    try await lifecycle.setPermission(.photos, .notDetermined, appID: Self.appID, on: device)

    let since = Date()
    let video = Self.output.appending(path: "crash.mp4")
    var start = clock.now
    let recording = try await lifecycle.startVideo(on: device, to: video)
    print("▸ Video recording started in \(clock.now - start)")

    let crashedAt: ContinuousClock.Instant
    do {
      crashedAt = try await crashInAbout(device: device, product: product, runner: runner)
    } catch {
      try? await recording.stop()
      throw error
    }

    start = clock.now
    try await recording.stop()
    let size = try FileManager.default.attributesOfItem(atPath: video.path)[.size] as? Int ?? 0
    print("▸ Video stopped in \(clock.now - start): \(size / 1024) KB")
    #expect(size > 0)

    start = clock.now
    let logs = try await lifecycle.appLogs(appID: Self.appID, on: device, since: since)
    print(
      "▸ \(logs.count) log lines (\(logs.filter { !$0.isSystem }.count) from the app) in "
        + "\(clock.now - start)")
    #expect(
      logs.contains { !$0.isSystem && $0.message == "Launched variant=bug-crash-settings" })

    // The report shows up a few seconds after the crash.
    var reports: [CrashReport] = []
    while reports.isEmpty, clock.now < crashedAt + .seconds(60) {
      reports = try await lifecycle.crashReports(appID: Self.appID, on: device, since: since)
      if reports.isEmpty { try await Task.sleep(for: .milliseconds(500)) }
    }
    print("▸ Crash report after \(clock.now - crashedAt): \(reports.first?.reason ?? "none")")
    let report = try #require(reports.first)
    // On simulators the report carries the signal only; Swift's message is in the app's log.
    #expect(report.reason == "Trace/BPT trap: 5")
    let fatalError = try await lifecycle.appLogs(appID: Self.appID, on: device, since: since)
      .first { $0.message.contains("Fatal error: bug-crash-settings") }
    #expect(fatalError?.isSystem == false)
    #expect(report.exception != nil)
    #expect(!report.frames.isEmpty)
    print("  \(report.exception ?? "?") · \(report.frames.prefix(3).joined(separator: " · "))")
  }

  /// Launches the crash variant and taps Settings › About (UIKit), which crashes the app. Returns
  /// when the crash happened.
  private func crashInAbout(
    device: DeviceID, product: DriverBuild.Product, runner: ProcessRunner
  ) async throws -> ContinuousClock.Instant {
    try await SimctlLifecycle(runner: runner).launch(
      Self.appID, on: device,
      arguments: [
        "-crampetSkipLogin", "-crampetDisableAnimations", "-crampetVariant", "bug-crash-settings",
      ],
      environment: [:])
    let driver = DriverProcess(
      xctestrun: product.xctestrun, device: device,
      log: Self.output.appending(path: "driver-evidence.log"), runner: runner)
    let client = try await driver.start()
    do {
      for query in [
        ElementQuery.label("Settings").type(.button), .label("About (UIKit)").type(.button),
      ] {
        _ = try await client.send(
          .act,
          ActPayload(
            appId: Self.appID, target: .element(query: query, expectedFrame: nil), action: .tap,
            timeoutMs: 10_000))
      }
    } catch let error as CrampetError where error.code == .appNotRunning {
      // The second tap can race the crash.
    } catch {
      await driver.stop()
      throw error
    }
    let crashedAt = ContinuousClock.now
    await driver.stop()
    return crashedAt
  }

  /// An incremental `xcodebuild build` of the fixture app (quick when nothing changed).
  func fixtureApp(device: DeviceID, runner: ProcessRunner) async throws -> URL {
    let products = "Build/Products/Debug-iphonesimulator/SampleApp.app"
    let derivedData = Self.output.appending(path: "dd-fixture")
    _ = try await runner.run(
      .xcrun([
        "xcodebuild", "build", "-quiet",
        "-project", Self.repo.appending(path: "fixtures/sample-ios-app/SampleApp.xcodeproj").path,
        "-scheme", "SampleApp",
        "-destination", "id=\(device.rawValue)",
        "-derivedDataPath", derivedData.path,
      ]),
      timeout: .seconds(900))
    return derivedData.appending(path: products)
  }
}

extension RawSnapshot.Node {
  /// Whether this node or any descendant satisfies `predicate`.
  fileprivate func contains(where predicate: (RawSnapshot.Node) -> Bool) -> Bool {
    predicate(self) || children.contains { $0.contains(where: predicate) }
  }
}
