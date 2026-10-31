import CrampetDevice
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetAgentTools

struct LifecycleRelauncherTests {
  private let build = URL(filePath: "/builds/App.app")

  private func relauncher(_ lifecycle: RecordingLifecycle) -> LifecycleRelauncher {
    LifecycleRelauncher(
      lifecycle: lifecycle, device: DeviceID(rawValue: "sim"), appID: "com.example.app",
      build: build, arguments: ["-skipLogin"], environment: ["MODE": "test"])
  }

  @Test func launchesWithTheRunsArgumentsAndEnvironment() async throws {
    let lifecycle = RecordingLifecycle()
    try await relauncher(lifecycle).relaunch(clearState: false)
    #expect(lifecycle.calls == ["launch com.example.app [\"-skipLogin\"] [\"MODE\": \"test\"]"])
  }

  @Test func clearStateReinstallsBeforeLaunching() async throws {
    let lifecycle = RecordingLifecycle()
    try await relauncher(lifecycle).relaunch(clearState: true)
    #expect(
      lifecycle.calls == [
        "uninstall com.example.app", "install /builds/App.app",
        "launch com.example.app [\"-skipLogin\"] [\"MODE\": \"test\"]",
      ])
  }
}

/// A `DeviceLifecycle` that records the calls the relauncher makes and fails any other.
private final class RecordingLifecycle: DeviceLifecycle {
  struct Recording: DeviceRecording {
    let file: URL
    func stop() async throws {}
  }

  private let log = Mutex<[String]>([])
  var calls: [String] { log.withLock { $0 } }

  func install(_ artifact: URL, on id: DeviceID) async throws {
    log.withLock { $0.append("install \(artifact.path)") }
  }

  func uninstall(_ appID: String, on id: DeviceID) async throws {
    log.withLock { $0.append("uninstall \(appID)") }
  }

  func launch(
    _ appID: String, on id: DeviceID, arguments: [String], environment: [String: String]
  ) async throws {
    log.withLock { $0.append("launch \(appID) \(arguments) \(environment)") }
  }

  private func unused() -> CrampetError {
    CrampetError(code: .internal, message: "Not used by a relaunch")
  }

  func list() async throws -> [DeviceInfo] { throw unused() }
  func boot(_ spec: DeviceSpec) async throws -> DeviceInfo { throw unused() }
  func deleteCreated() async throws -> [DeviceInfo] { throw unused() }
  func shutdown(_ id: DeviceID) async throws { throw unused() }
  func terminate(_ appID: String, on id: DeviceID) async throws { throw unused() }
  func openURL(_ url: URL, on id: DeviceID) async throws { throw unused() }
  func screenshot(on id: DeviceID) async throws -> Data { throw unused() }
  func prepare(_ id: DeviceID, settings: DeviceSettings) async throws { throw unused() }
  func setPermission(
    _ permission: Permission, _ state: Permission.State, appID: String, on id: DeviceID
  ) async throws { throw unused() }
  func startVideo(on id: DeviceID, to file: URL) async throws -> Recording { throw unused() }
  func appLogs(appID: String, on id: DeviceID, since: Date) async throws -> [LogLine] {
    throw unused()
  }
  func crashReports(appID: String, on id: DeviceID, since: Date) async throws -> [CrashReport] {
    throw unused()
  }
  func crashReport(appID: String, on id: DeviceID, since: Date) async throws -> CrashReport? {
    throw unused()
  }
}
