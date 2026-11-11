import CrampetAgents
import CrampetDevice
import CrampetPrimitives
import CrampetProjects
import Foundation
import Synchronization

@testable import CrampetEngine

/// Adapters for run sessions without Xcode or a simulator: builds that succeed at once (or fail,
/// or wait for `builds.release()`), one booted "iPhone 17", and a driver that is `ui` and logs
/// that it typed `typed`.
final class FakePlatform: Sendable {
  let builds: FakeBuildStrategy
  let device: FakeLifecycle
  let drivers: FakeDrivers
  private let calls = CallLog()

  init(
    ui: any UIDriver, buildFailure: CrampetError? = nil, gated: Bool = false,
    typed: String? = nil
  ) {
    builds = FakeBuildStrategy(failure: buildFailure, gated: gated)
    device = FakeLifecycle(log: calls)
    drivers = FakeDrivers(ui: ui, log: calls, typed: typed)
  }

  var adapters: Engine.Adapters { adapters(agents: nil) }

  /// With agents on `agents`, a scripted backend.
  func adapters(agents: (any AgentBackend)?) -> Engine.Adapters {
    Engine.Adapters(
      builds: builds, devices: device, xcode: FakeXcode(apps: [:]), drivers: drivers,
      apiKeys: MemoryAPIKeyStore(), agentSecrets: MemoryAgentSecretStore(),
      loginShell: FakeLoginShell(), agents: agents)
  }

  /// The driver's and the device's calls that change something, in order.
  var log: [String] { calls.entries }
}

/// Calls to fakes, in the order they happened.
final class CallLog: Sendable {
  private let calls = Mutex<[String]>([])

  var entries: [String] { calls.withLock(\.self) }

  func note(_ call: String) {
    calls.withLock { $0.append(call) }
  }
}

/// A driver that is `ui`.
struct FakeDrivers: DriverLauncher {
  let ui: any UIDriver
  let log: CallLog
  let typed: String?

  func build() async throws -> URL {
    log.note("buildDriver")
    return URL(filePath: "/drivers/CrampetDriver.xctestrun")
  }

  /// Writes `typed` to the driver's log, as XCTest logs a typed text.
  func start(_ driver: URL, on device: DeviceID, log: URL, redacting redaction: SecretRedaction)
    async throws -> any LaunchedDriver
  {
    self.log.note("startDriver \(device)")
    if let typed {
      try FileManager.default.createDirectory(
        at: log.deletingLastPathComponent(), withIntermediateDirectories: true)
      try Data(redaction.redacting("Type '\(typed)' into Application\n").utf8).write(to: log)
    }
    return FakeDriver(ui: ui) { self.log.note("stopDriver") }
  }
}

struct FakeDriver: LaunchedDriver {
  let ui: any UIDriver
  let stopped: @Sendable () -> Void

  func hasExited() async -> Bool { false }

  func stop() async { stopped() }
}

/// One booted "iPhone 17" on iOS 27.0, `sim-1`, whose screenshots are four bytes.
final class FakeLifecycle: DeviceLifecycle {
  typealias Recording = FakeSimulators.Recording

  static let id = DeviceID("sim-1")
  private let log: CallLog

  init(log: CallLog) {
    self.log = log
  }

  private func note(_ call: String) {
    log.note(call)
  }

  static let device = DeviceInfo(
    id: id, name: "iPhone 17", osName: "iOS", osVersion: OSVersion([27, 0]), state: .booted)

  func list() async throws -> [DeviceInfo] { [Self.device] }

  func boot(_ spec: DeviceSpec) async throws -> DeviceInfo {
    note("boot \(spec) in \(spec.locale)")
    guard spec.id == nil || spec.id == Self.id else {
      throw CrampetError(code: .deviceNotFound, message: "No simulator \(spec)")
    }
    return Self.device
  }

  func deleteCreated() async throws -> [DeviceInfo] { [] }

  func shutdown(_ id: DeviceID) async throws {}

  func install(_ artifact: URL, on id: DeviceID) async throws {
    note("install \(artifact.lastPathComponent)")
  }

  func uninstall(_ appID: String, on id: DeviceID) async throws {}

  func launch(
    _ appID: String, on id: DeviceID, arguments: [String], environment: [String: String]
  ) async throws {}

  func terminate(_ appID: String, on id: DeviceID) async throws {}

  func openURL(_ url: URL, on id: DeviceID) async throws {}

  func screenshot(on id: DeviceID) async throws -> Data { Data([0x89, 0x50, 0x4E, 0x47]) }

  func prepare(_ id: DeviceID, settings: DeviceSettings) async throws {}

  func setPermission(
    _ permission: Permission, _ state: Permission.State, appID: String, on id: DeviceID
  ) async throws {}

  func startVideo(on id: DeviceID, to file: URL) async throws -> Recording {
    Recording(file: file)
  }

  func appLogs(appID: String, on id: DeviceID, since: Date) async throws -> [LogLine] { [] }

  func crashReports(appID: String, on id: DeviceID, since: Date) async throws -> [CrashReport] {
    []
  }

  func crashReport(appID: String, on id: DeviceID, since: Date) async throws -> CrashReport? {
    nil
  }
}
