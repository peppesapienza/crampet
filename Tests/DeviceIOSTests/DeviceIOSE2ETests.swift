import CrampetDevice
import CrampetDriver
import Foundation
import Testing

@testable import CrampetDeviceIOS

/// The whole host-side iOS stack against a real simulator: boot, build + cache the driver, install
/// and launch the fixture app, start the driver, snapshot, stop. Takes minutes on a cold cache.
///
///     CRAMPET_E2E=1 swift test --filter DeviceIOSE2ETests
@Suite(.enabled(if: ProcessInfo.processInfo.environment["CRAMPET_E2E"] == "1"))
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

  /// The spike's build if present, else a fresh `xcodebuild build` of the fixture app.
  func fixtureApp(device: DeviceID, runner: ProcessRunner) async throws -> URL {
    let products = "Build/Products/Debug-iphonesimulator/SampleApp.app"
    let spike = Self.repo.appending(path: ".build/spike-01/dd-fixture/\(products)")
    if FileManager.default.fileExists(atPath: spike.path) { return spike }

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

extension RawNode {
  /// Whether this node or any descendant satisfies `predicate`.
  fileprivate func contains(where predicate: (RawNode) -> Bool) -> Bool {
    predicate(self) || children.contains { $0.contains(where: predicate) }
  }
}
