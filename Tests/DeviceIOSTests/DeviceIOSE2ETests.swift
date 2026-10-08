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
///
/// `CRAMPET_E2E_DEVICE_ID` picks the simulator (see `E2E`).
extension E2E {
  @Suite
  struct DeviceIOSE2ETests {
    @Test(.timeLimit(.minutes(30)))
    func driverServesTheFixtureApp() async throws {
      let clock = ContinuousClock()
      let runner = ProcessRunner()
      let lifecycle = SimctlLifecycle(runner: runner)

      var start = clock.now
      let device = try await lifecycle.boot(E2E.device)
      print("▸ Booted \(device) in \(clock.now - start)")

      start = clock.now
      let driverBuild = DriverBuild(
        sourceRoot: E2E.repo, cacheRoot: E2E.output.appending(path: "drivers"), runner: runner)
      let product = try await driverBuild.build()
      print(
        "▸ Driver build (\(product.wasCached ? "cached" : "cold"), key \(product.cacheKey)) "
          + "in \(clock.now - start)")

      start = clock.now
      let app = try await fixtureApp(device: device, runner: runner)
      try await lifecycle.install(app, on: device)
      try await lifecycle.launch(
        E2E.appID, on: device, arguments: ["-crampetSkipLogin"], environment: [:])
      print("▸ Fixture app installed and launched in \(clock.now - start)")

      start = clock.now
      let driver = DriverProcess(
        xctestrun: product.xctestrun, device: device,
        log: E2E.output.appending(path: "driver.log"), runner: runner)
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
          let snapshot = try await client.send(.snapshot, SnapshotPayload(appId: E2E.appID))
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
      let device = try await lifecycle.boot(E2E.device)
      let product = try await DriverBuild(
        sourceRoot: E2E.repo, cacheRoot: E2E.output.appending(path: "drivers"), runner: runner
      ).build()
      try? await lifecycle.uninstall(E2E.appID, on: device)
      try await lifecycle.install(try await fixtureApp(device: device, runner: runner), on: device)

      // Settings: read back through simctl itself.
      try await lifecycle.prepare(device, settings: .standard)
      let statusBar = try await runner.run(
        .xcrun(["simctl", "status_bar", device.rawValue, "list"]))
      #expect(statusBar.stdoutText.contains("Time: 9:41"))
      let appearance = try await runner.run(
        .xcrun(["simctl", "ui", device.rawValue, "appearance"]))
      #expect(appearance.stdoutText.trimmingCharacters(in: .whitespacesAndNewlines) == "light")
      try await lifecycle.setPermission(.photos, .granted, appID: E2E.appID, on: device)
      try await lifecycle.setPermission(.photos, .notDetermined, appID: E2E.appID, on: device)

      let since = Date.now
      let video = E2E.output.appending(path: "crash.mp4")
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
      let logs = try await lifecycle.appLogs(appID: E2E.appID, on: device, since: since)
      print(
        "▸ \(logs.count) log lines (\(logs.count(where: { !$0.isSystem })) from the app) in "
          + "\(clock.now - start)")
      #expect(
        logs.contains { !$0.isSystem && $0.message == "Launched variant=bug-crash-settings" })

      // The report shows up a few seconds after the crash.
      var reports: [CrashReport] = []
      while reports.isEmpty, clock.now < crashedAt + .seconds(60) {
        reports = try await lifecycle.crashReports(appID: E2E.appID, on: device, since: since)
        if reports.isEmpty { try await Task.sleep(for: .milliseconds(500)) }
      }
      print("▸ Crash report after \(clock.now - crashedAt): \(reports.first?.reason ?? "none")")
      let report = try #require(reports.first)
      // On simulators the report carries the signal only; Swift's message is in the app's log.
      #expect(report.reason == "Trace/BPT trap: 5")
      let fatalError = try await lifecycle.appLogs(appID: E2E.appID, on: device, since: since)
        .first { $0.message.contains("Fatal error: bug-crash-settings") }
      #expect(fatalError?.isSystem == false)
      #expect(report.exception != nil)
      #expect(!report.frames.isEmpty)
      print("  \(report.exception ?? "?") · \(report.frames.prefix(3).joined(separator: " · "))")
    }

    /// The fixture's in-app alert ("Delete card?" on the single-use card screen) through the
    /// driver's `alert` command: read it, cancel it, then confirm it and see the card go. Also
    /// records where a SwiftUI alert lands in a snapshot: in the app's own tree, not on a system
    /// surface, so `DeviceSession` lets an agent tap its buttons by ref.
    @Test(.timeLimit(.minutes(30)))
    func driverHandlesTheInAppAlert() async throws {
      let runner = ProcessRunner()
      let lifecycle = SimctlLifecycle(runner: runner)
      let device = try await lifecycle.boot(E2E.device)
      let product = try await DriverBuild(
        sourceRoot: E2E.repo, cacheRoot: E2E.output.appending(path: "drivers"), runner: runner
      ).build()
      try await lifecycle.install(try await fixtureApp(device: device, runner: runner), on: device)
      try await lifecycle.launch(
        E2E.appID, on: device, arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"],
        environment: [:])
      let driver = DriverProcess(
        xctestrun: product.xctestrun, device: device,
        log: E2E.output.appending(path: "driver-alert.log"), runner: runner)
      let client = try await driver.start()
      do {
        try await checkInAppAlert(client)
      } catch {
        await driver.stop()
        throw error
      }
      await driver.stop()
    }

    private func checkInAppAlert(_ client: DriverClient) async throws {
      try await client.waitForForeground(E2E.appID)
      let card = CrampetDriver.ElementQuery.label("Single-use card").type(.button)
      try await client.act(.tap, on: .label("Pay").type(.button))
      try await client.act(.scrollIntoView, on: card)
      try await client.act(.tap, on: card)
      try await client.act(.tap, on: .label("Got it").type(.button))  // first visit per launch
      try await client.act(.tap, on: .identifier("suc.generate"))
      try await client.waitFor(identifier: "suc.cardNumber")

      // Read it: title, message and both buttons.
      try await client.act(.tap, on: .identifier("suc.delete"))
      let shown = try await client.send(
        .alert, AlertPayload(action: .get, appId: E2E.appID, timeoutMs: 3000))
      let alert = try #require(shown.alert)
      print("▸ In-app alert: \(alert)")
      #expect(alert.title == "Delete card?")
      #expect(alert.message == "The card number stops working right away.")
      // Each SwiftUI alert button is nested in another with the same label: listed once.
      #expect(alert.buttons.sorted() == ["Cancel", "Delete"])
      // Without the app's id, only system (SpringBoard) alerts count.
      let systemOnly = try await client.send(.alert, AlertPayload(action: .get, timeoutMs: 0))
      #expect(systemOnly.alert == nil)

      // Where agents see it: the alert is part of the app's tree, not a system surface, so an
      // agent can tap its buttons by ref like any other element.
      let session = DeviceSession(appID: E2E.appID, driver: XCUITestUIDriver(client: client))
      let snapshot = try await session.observe()
      print("▸ Agent view with the alert open:\n\(snapshot.agentView())")
      #expect(snapshot.system.isEmpty)
      let alertNode = try #require(snapshot.root.preOrder.first { $0.role == .alert })
      #expect(alertNode.label == "Delete card?")
      let cancel = try #require(
        alertNode.preOrder.first { $0.role == .button && $0.label == "Cancel" })
      #expect(cancel.identifier == "suc.deleteCancel")
      let query = snapshot.query(for: cancel)?.description ?? "none"
      print("▸ Cancel is \(cancel.ref), found again by \(query)")
      let tapped = try await session.tap(cancel.ref)
      #expect(tapped.changed)
      try await client.waitForNoAlert(E2E.appID)
      try await client.waitFor(identifier: "suc.cardNumber", timeoutMs: 0)

      // Cancel through the alert command: the card stays.
      try await client.act(.tap, on: .identifier("suc.delete"))
      let dismissed = try await client.send(
        .alert, AlertPayload(action: .dismiss, appId: E2E.appID))
      #expect(dismissed.alert?.title == "Delete card?")
      try await client.waitForNoAlert(E2E.appID)
      try await client.waitFor(identifier: "suc.cardNumber", timeoutMs: 0)

      // Confirm through the alert command: the card is deleted.
      try await client.act(.tap, on: .identifier("suc.delete"))
      _ = try await client.send(
        .alert,
        AlertPayload(action: .tapButton(label: "Delete"), appId: E2E.appID, timeoutMs: 3000))
      try await client.waitForNoAlert(E2E.appID)
      try await client.waitFor(identifier: "suc.deleted")
      let after = try await client.send(.snapshot, SnapshotPayload(appId: E2E.appID))
      #expect(!after.app.contains { $0.identifier == "suc.cardNumber" })
    }

    /// Launches the crash variant and taps Settings › About (UIKit), which crashes the app. Returns
    /// when the crash happened.
    private func crashInAbout(
      device: DeviceID, product: DriverBuild.Product, runner: ProcessRunner
    ) async throws -> ContinuousClock.Instant {
      try await SimctlLifecycle(runner: runner).launch(
        E2E.appID, on: device,
        arguments: [
          "-crampetSkipLogin", "-crampetDisableAnimations", "-crampetVariant", "bug-crash-settings",
        ],
        environment: [:])
      let driver = DriverProcess(
        xctestrun: product.xctestrun, device: device,
        log: E2E.output.appending(path: "driver-evidence.log"), runner: runner)
      let client = try await driver.start()
      do {
        for query in [
          ElementQuery.label("Settings").type(.button), .label("About (UIKit)").type(.button),
        ] {
          _ = try await client.send(
            .act,
            ActPayload(
              appId: E2E.appID, target: .element(query: query, expectedFrame: nil), action: .tap,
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
      let derivedData = E2E.output.appending(path: "dd-fixture")
      _ = try await runner.run(
        .xcrun([
          "xcodebuild", "build", "-quiet",
          "-project", E2E.repo.appending(path: "fixtures/sample-ios-app/SampleApp.xcodeproj").path,
          "-scheme", "SampleApp",
          "-destination", "id=\(device.rawValue)",
          "-derivedDataPath", derivedData.path,
        ]),
        timeout: .seconds(900))
      return derivedData.appending(path: products)
    }
  }
}

extension DriverClient {
  /// Acts on the element `query` finds in the fixture app.
  fileprivate func act(
    _ action: ActPayload.Action, on query: CrampetDriver.ElementQuery, timeoutMs: Int = 5000
  ) async throws {
    _ = try await send(
      .act,
      ActPayload(
        appId: E2E.appID, target: .element(query: query, expectedFrame: nil),
        action: action, timeoutMs: timeoutMs))
  }

  /// Polls snapshots until an element with `identifier` shows up (one look when `timeoutMs` is 0).
  fileprivate func waitFor(identifier: String, timeoutMs: Int = 8000) async throws {
    let deadline = ContinuousClock.now + .milliseconds(timeoutMs)
    while true {
      let snapshot = try await send(.snapshot, SnapshotPayload(appId: E2E.appID))
      if snapshot.app.contains(where: { $0.identifier == identifier }) { return }
      guard ContinuousClock.now < deadline else {
        throw CrampetError(code: .targetNotFound, message: "\(identifier) didn't show up")
      }
      try await Task.sleep(for: .milliseconds(200))
    }
  }

  /// Polls until no alert-style prompt shows, in the app or the system.
  fileprivate func waitForNoAlert(_ appID: String, timeoutMs: Int = 3000) async throws {
    let deadline = ContinuousClock.now + .milliseconds(timeoutMs)
    while try await send(.alert, AlertPayload(action: .get, appId: appID, timeoutMs: 0)).alert
      != nil
    {
      guard ContinuousClock.now < deadline else {
        throw CrampetError(code: .internal, message: "The alert is still showing")
      }
      try await Task.sleep(for: .milliseconds(200))
    }
  }

  /// `simctl launch` returns before XCTest sees the app in the foreground.
  fileprivate func waitForForeground(_ appID: String) async throws {
    let deadline = ContinuousClock.now + .seconds(10)
    while try await send(.appState, AppPayload(appId: appID)).state != .foreground {
      guard ContinuousClock.now < deadline else {
        throw CrampetError(code: .appNotRunning, message: "\(appID) isn't in the foreground")
      }
      try await Task.sleep(for: .milliseconds(100))
    }
  }
}

extension RawSnapshot.Node {
  /// Whether this node or any descendant satisfies `predicate`.
  fileprivate func contains(where predicate: (RawSnapshot.Node) -> Bool) -> Bool {
    predicate(self) || children.contains { $0.contains(where: predicate) }
  }
}
