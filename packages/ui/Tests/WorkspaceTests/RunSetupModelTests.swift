import CrampetDevice
import CrampetEngine
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetWorkspace

@MainActor
struct RunSetupModelTests {
  @Test func readsTheProjectsEnvironmentsAndTheSimulatorsARunCanPick() async throws {
    let launcher = FakeLauncher()
    let model = RunSetupModel(launcher: launcher)

    await model.open(try .withEnvironments("staging", "local"))

    #expect(model.environments == ["local", "staging"])
    #expect(model.environment == nil)
    #expect(model.devices.map(\.name) == ["iPhone 17", "iPhone Air"])
    #expect(model.pinnedModel == "iPhone 17")
    #expect(model.deviceTitle == "iPhone 17")
  }

  @Test func theOnlyEnvironmentIsTheOneRunsUse() async throws {
    let model = RunSetupModel(launcher: FakeLauncher())

    await model.open(try .withEnvironments("local"))

    #expect(model.environment == "local")
  }

  @Test func startsARunWithThePickedEnvironmentAndDevice() async throws {
    let launcher = FakeLauncher()
    let model = RunSetupModel(launcher: launcher)
    await model.open(try .withEnvironments("local", "staging"))
    model.environment = "staging"
    model.device = FakeLauncher.air.id

    let session = await model.start(flows: ["auth.sign-in"], tags: ["smoke"])

    #expect(session == launcher.session)
    let request = try #require(await launcher.requests.first)
    #expect(request.flows == ["auth.sign-in"])
    #expect(request.tags == ["smoke"])
    #expect(request.environment == "staging")
    #expect(request.device == FakeLauncher.air.id)
    #expect(request.trigger == .app)
    #expect(request.heal == .off)
    #expect(model.deviceTitle == "iPhone Air")
  }

  @Test func aRunThatDoesntStartSaysWhy() async throws {
    let launcher = FakeLauncher()
    await launcher.fail(with: CrampetError(code: .invalidArguments, message: "No value for X"))
    let model = RunSetupModel(launcher: launcher)
    await model.open(try .withEnvironments("local"))

    let session = await model.start()

    #expect(session == nil)
    #expect(model.startFailure?.message == "No value for X")
    #expect(!model.isStarting)
  }

  @Test func aRunNeedsAnOpenProject() async {
    let launcher = FakeLauncher()
    let model = RunSetupModel(launcher: launcher)

    #expect(await model.start() == nil)
    #expect(await launcher.requests.isEmpty)
  }

  @Test func aPickThatNoLongerExistsIsDropped() async throws {
    let model = RunSetupModel(launcher: FakeLauncher())
    await model.open(try .withEnvironments("local", "staging"))
    model.environment = "staging"
    model.device = DeviceID("gone")

    await model.open(try .withEnvironments("local", "qa"))

    #expect(model.environment == nil)
    #expect(model.device == nil)
  }

  @Test func noSimulatorsLeavesTheListEmptyAndSaysWhy() async throws {
    let launcher = FakeLauncher()
    await launcher.failListing(with: CrampetError(code: .deviceNotFound, message: "None"))
    let model = RunSetupModel(launcher: launcher)

    await model.open(try .withEnvironments("local"))

    #expect(model.devices.isEmpty)
    #expect(model.devicesFailure?.code == .deviceNotFound)
    #expect(model.deviceTitle == "iPhone 17")
  }

  @Test func cancellingStopsTheSession() async {
    let launcher = FakeLauncher()
    let model = RunSetupModel(launcher: launcher)

    await model.cancel(launcher.session)

    #expect(await launcher.cancelled == [launcher.session])
  }
}

extension Project {
  fileprivate static func withEnvironments(_ names: String...) throws -> Project {
    try Project(
      root: URL(filePath: "/work/app"),
      config: ProjectConfig(
        id: "3F2504E0-4F89-41D3-9A0C-0305E82C3301",
        targets: .init(
          ios: .init(
            container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example.app")),
        device: .init(ios: .init(model: "iPhone 17")),
        environments: Dictionary(
          uniqueKeysWithValues: try names.map { ($0, try ProjectConfig.Environment()) })))
  }
}

private actor FakeLauncher: RunLauncher {
  static let phone = DeviceInfo(
    id: DeviceID("phone"), name: "iPhone 17", osName: "iOS", osVersion: OSVersion([27, 0]),
    state: .booted)
  static let air = DeviceInfo(
    id: DeviceID("air"), name: "iPhone Air", osName: "iOS", osVersion: OSVersion([27, 0]),
    state: .shutdown)

  nonisolated let session = SessionID()
  private(set) var requests: [RunRequest] = []
  private(set) var cancelled: [SessionID] = []
  private var failure: CrampetError?
  private var listingFailure: CrampetError?

  func fail(with error: CrampetError) { failure = error }
  func failListing(with error: CrampetError) { listingFailure = error }

  func launch(_ project: Project, _ request: RunRequest) async throws -> SessionID {
    if let failure { throw failure }
    requests.append(request)
    return session
  }

  func cancel(_ session: SessionID) async { cancelled.append(session) }

  func simulators() async throws -> [DeviceInfo] {
    if let listingFailure { throw listingFailure }
    return [Self.phone, Self.air]
  }
}
