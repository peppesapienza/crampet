import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetEngine

/// `Engine.openDevice`: a device prepared as a run does, and the device tools called by name on a
/// fake platform.
struct EngineDeviceToolsTests {
  static let request = DeviceRequest(device: FakeLifecycle.id)

  @Test(.timeLimit(.minutes(1)))
  func openingPreparesTheDeviceAndRefsHoldFromOneCallToTheNext() async throws {
    let ui = ForegroundDriver(ScriptedDriver(screens: EngineRunTests.screens))
    let (engine, platform, project) = try await Self.setUp(ui: ui)

    let bench = try await engine.openDevice(
      project, DeviceRequest(device: FakeLifecycle.id, launchArguments: ["-skipLogin"]))
    #expect(bench.device.name == "iPhone 17")
    #expect(bench.appID == "com.example.app")
    // As in a run: the device boots while the builds run.
    #expect(Set(platform.log.prefix(2)) == ["buildDriver", "boot id sim-1 in en_US"])
    #expect(platform.log.dropFirst(2) == ["install App.app", "startDriver sim-1"])
    let names = bench.tools.map(\.name)
    #expect(
      names.contains("observe") && names.contains("relaunch") && names.contains("fill_secret"))

    let home = try await bench.call("observe")
    #expect(!home.isError && home.text.contains("home.next"))
    // The ref comes from the call above; the next call uses it.
    let tapped = try await bench.call("tap", arguments: #"{"ref":"e3"}"#)
    #expect(!tapped.isError && tapped.text.hasPrefix("Tapped e3."))
    #expect(tapped.text.contains("next.title"))
    #expect(ui.actions.count == 1)

    await bench.stop()
    #expect(platform.log.last == "stopDriver")
  }

  @Test(.timeLimit(.minutes(1)))
  func aRefusalIsAnErrorResultAndABadCallThrows() async throws {
    let ui = ForegroundDriver(ScriptedDriver(screens: EngineRunTests.screens))
    let (engine, _, project) = try await Self.setUp(ui: ui)
    let bench = try await engine.openDevice(project, Self.request)

    // A ref nobody handed out: the agent gets an error it can recover from.
    let stale = try await bench.call("tap", arguments: #"{"ref":"e99"}"#)
    #expect(stale.isError)
    await #expect(throws: CrampetError.self) { try await bench.call("no_such_tool") }
    await #expect(throws: CrampetError.self) { try await bench.call("tap", arguments: "[1]") }
    await #expect(throws: CrampetError.self) { try await bench.call("tap", arguments: "{") }
    await bench.stop()
  }

  @Test(.timeLimit(.minutes(1)))
  func fillSecretTypesTheValueAndNeverShowsIt() async throws {
    let ui = ForegroundDriver(
      ScriptedDriver(screens: [
        [.init(.textField, "TextField", identifier: "pin", label: "PIN")],
        // The field echoes what was typed.
        [.init(.textField, "TextField", identifier: "pin", label: "482915")],
      ]))
    let (engine, _, project) = try await Self.setUp(ui: ui, environment: ["SECRET_PIN": "482915"])

    let bench = try await engine.openDevice(project, Self.request)
    _ = try await bench.call("observe")
    let filled = try await bench.call("fill_secret", arguments: #"{"ref":"e2","name":"PIN"}"#)
    #expect(!filled.isError && filled.text.contains("${secrets.PIN}"))
    #expect(!filled.text.contains("482915"))
    #expect(ui.actions.first?.contains("482915") == true)
    let echoed = try await bench.call("observe")
    #expect(!echoed.text.contains("482915") && echoed.text.contains("${secrets.PIN}"))

    let missing = try await bench.call("fill_secret", arguments: #"{"ref":"e2","name":"NOPE"}"#)
    #expect(missing.isError)
    await bench.stop()
  }

  @Test func aFailedBuildLeavesNothingRunning() async throws {
    let failure = CrampetError(code: .buildFailed, message: "no")
    let ui = ForegroundDriver(ScriptedDriver(screens: EngineRunTests.screens))
    let (engine, platform, project) = try await Self.setUp(ui: ui, buildFailure: failure)
    await #expect(throws: CrampetError.self) { try await engine.openDevice(project, Self.request) }
    #expect(!platform.log.contains("startDriver sim-1"))
  }

  @Test func anUndeclaredEnvironmentIsRefused() async throws {
    let ui = ForegroundDriver(ScriptedDriver(screens: EngineRunTests.screens))
    let (engine, platform, project) = try await Self.setUp(ui: ui)
    await #expect(throws: CrampetError.self) {
      try await engine.openDevice(project, DeviceRequest(environment: "nowhere"))
    }
    #expect(platform.log.isEmpty)
  }

  static func setUp(
    ui: any UIDriver, buildFailure: CrampetError? = nil, environment: [String: String] = [:]
  ) async throws -> (Engine, FakePlatform, Project) {
    let platform = FakePlatform(ui: ui, buildFailure: buildFailure)
    let engine = Engine(
      configuration: EngineConfiguration(
        store: try TestProjects.folder().appending(path: "store"), environment: environment),
      adapters: platform.adapters)
    let root = try TestProjects.project()
    return (engine, platform, try await engine.openProject(at: root))
  }
}

/// A scripted driver whose app is always in the foreground, as a launched one is.
final class ForegroundDriver: ScreenOnlyDriver {
  private let scripted: ScriptedDriver

  init(_ scripted: ScriptedDriver) {
    self.scripted = scripted
  }

  var actions: [String] { scripted.actions }

  func appState(of appID: String) async throws -> AppState { .foreground }

  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot
  {
    try await scripted.snapshot(
      of: appID, generation: generation, includingSystemSurfaces: includingSystemSurfaces)
  }

  func act(
    _ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration
  ) async throws -> ActionOutcome {
    try await scripted.act(action, on: target, in: appID, timeout: timeout)
  }

  func hideKeyboard(in appID: String) async throws {
    try await scripted.hideKeyboard(in: appID)
  }
}
