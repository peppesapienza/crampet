import CrampetAgents
import CrampetDevice
import CrampetPrimitives
import CrampetProjects
import Foundation
import Synchronization

@testable import CrampetEngine

extension Engine.Adapters {
  /// Fakes of every adapter: these simulators, this Xcode project's apps, and builds that record
  /// what they were asked for.
  static func fake(
    simulators: [DeviceInfo] = [], apps: [String: [XcodeApp]] = [:],
    builds: FakeBuildStrategy = FakeBuildStrategy(),
    apiKeys: some APIKeyStore = MemoryAPIKeyStore(),
    agentSecrets: some AgentSecretStore = MemoryAgentSecretStore(),
    loginShell: some LoginShellReading = FakeLoginShell()
  ) -> Self {
    Self(
      builds: builds, devices: FakeSimulators(devices: simulators), xcode: FakeXcode(apps: apps),
      drivers: NoDrivers(), apiKeys: apiKeys, agentSecrets: agentSecrets, loginShell: loginShell)
  }
}

extension TestProjects {
  /// An engine with a store of its own and fake adapters.
  static func engine(adapters: Engine.Adapters) throws -> Engine {
    Engine(configuration: try engine().configuration, adapters: adapters)
  }
}

/// Builds nothing: returns a `.app` path under the root and records each call.
final class FakeBuildStrategy: BuildStrategy {
  struct Call: Equatable {
    let target: AppTarget
    let project: ProjectID
    let root: URL
    let force: Bool
  }

  private let calls = Mutex<[Call]>([])
  private let failure: CrampetError?
  private let gate: AsyncStream<Void>
  private let opener: AsyncStream<Void>.Continuation

  /// - Parameters:
  ///   - failure: What every build throws.
  ///   - gated: Whether a build waits for `release()`.
  init(failure: CrampetError? = nil, gated: Bool = false) {
    self.failure = failure
    (gate, opener) = AsyncStream.makeStream(of: Void.self)
    if !gated { release() }
  }

  var received: [Call] { calls.withLock(\.self) }

  /// Lets a gated build go on.
  func release() {
    opener.yield()
    opener.finish()
  }

  func build(_ target: AppTarget, of project: ProjectID, at root: URL, force: Bool) async throws
    -> Build
  {
    for await _ in gate { break }
    calls.withLock {
      $0.append(Call(target: target, project: project, root: root, force: force))
    }
    if let failure { throw failure }
    return Build(
      target: target, fingerprint: "0123456789abcdef",
      artifact: root.appending(path: "Build/App.app"), createdAt: .now)
  }
}

/// A Mac with these simulators; only `list()` works.
struct FakeSimulators: DeviceLifecycle {
  struct Recording: DeviceRecording {
    let file: URL
    func stop() async throws {}
  }

  let devices: [DeviceInfo]

  func list() async throws -> [DeviceInfo] { devices }

  private var unsupported: CrampetError {
    CrampetError(code: .unsupported, message: "FakeSimulators only lists devices")
  }

  func boot(_ spec: DeviceSpec) async throws -> DeviceInfo { throw unsupported }
  func deleteCreated() async throws -> [DeviceInfo] { throw unsupported }
  func shutdown(_ id: DeviceID) async throws { throw unsupported }
  func install(_ artifact: URL, on id: DeviceID) async throws { throw unsupported }
  func uninstall(_ appID: String, on id: DeviceID) async throws { throw unsupported }
  func launch(
    _ appID: String, on id: DeviceID, arguments: [String], environment: [String: String]
  ) async throws { throw unsupported }
  func terminate(_ appID: String, on id: DeviceID) async throws { throw unsupported }
  func openURL(_ url: URL, on id: DeviceID) async throws { throw unsupported }
  func screenshot(on id: DeviceID) async throws -> Data { throw unsupported }
  func prepare(_ id: DeviceID, settings: DeviceSettings) async throws { throw unsupported }
  func setPermission(
    _ permission: Permission, _ state: Permission.State, appID: String, on id: DeviceID
  ) async throws { throw unsupported }
  func startVideo(on id: DeviceID, to file: URL) async throws -> Recording { throw unsupported }
  func appLogs(appID: String, on id: DeviceID, since: Date) async throws -> [LogLine] {
    throw unsupported
  }
  func crashReports(appID: String, on id: DeviceID, since: Date) async throws -> [CrashReport] {
    throw unsupported
  }
  func crashReport(appID: String, on id: DeviceID, since: Date) async throws -> CrashReport? {
    throw unsupported
  }
}

/// Every container's schemes are the keys of `apps`, each building its apps.
struct FakeXcode: XcodeProjectReader {
  let apps: [String: [XcodeApp]]

  func schemes(in container: ProjectConfig.IOSTarget.Container, root: URL) async throws
    -> [String]
  { apps.keys.sorted() }

  func apps(of scheme: String, in container: ProjectConfig.IOSTarget.Container, root: URL)
    async throws -> [XcodeApp]
  { apps[scheme] ?? [] }
}

extension DeviceInfo {
  /// An available, shut-down simulator.
  static func simulator(_ name: String, _ version: String) -> DeviceInfo {
    DeviceInfo(
      id: DeviceID("\(name) \(version)"), name: name, osName: "iOS",
      osVersion: OSVersion(version)!, state: .shutdown)
  }
}

/// Builds and starts no driver.
struct NoDrivers: DriverLauncher {
  private var unsupported: CrampetError {
    CrampetError(code: .unsupported, message: "NoDrivers has no driver")
  }

  func build() async throws -> URL { throw unsupported }

  func start(_ driver: URL, on device: DeviceID, log: URL, redacting redaction: SecretRedaction)
    async throws -> any LaunchedDriver
  {
    throw unsupported
  }
}
