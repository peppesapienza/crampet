import CrampetDevice
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetEngine

/// `crampet init`'s use case: the inspected app, a new id and a pinned device (D49), written so
/// that opening the project reads them back.
struct EngineInitTests {
  static let app = XcodeApp(target: "App", bundleID: "com.example.app", configuration: "Debug")
  static let staging = XcodeApp(
    target: "App", bundleID: "com.example.app.staging", configuration: "Staging")
  static let target = AppTarget.ios(
    .init(container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example.app"))
  static let simulators: [DeviceInfo] = [
    .simulator("iPhone 17", "27.0"), .simulator("iPhone 18 Pro Max", "27.0"),
    .simulator("iPhone 18 Pro", "27.0"), .simulator("iPhone 18", "27.0"),
    .simulator("iPhone 18", "26.4"), .simulator("iPhone Air", "27.1"),
    .simulator("iPad Pro 13-inch (M5)", "27.1"),
  ]

  static func appFolder() throws -> URL {
    let root = try TestProjects.folder()
    try FileManager.default.createDirectory(
      at: root.appending(path: "App.xcodeproj"), withIntermediateDirectories: true)
    return root
  }

  static func engine(
    simulators: [DeviceInfo] = simulators, apps: [String: [XcodeApp]] = ["App": [app]]
  ) throws -> Engine {
    try TestProjects.engine(adapters: .fake(simulators: simulators, apps: apps))
  }

  @Test func writesTheAppANewIDAndTheNewestIPhone() async throws {
    let root = try Self.appFolder()
    let engine = try Self.engine()

    let project = try await engine.initProject(at: root)

    #expect(UUID(uuidString: project.id.rawValue) != nil)
    #expect(project.config.targets.ios.map(AppTarget.ios) == Self.target)
    // The newest runtime an iPhone has, then the latest generation's shortest name.
    #expect(project.config.device.ios == .init(model: "iPhone Air", os: "27"))
    #expect(try await engine.openProject(at: root) == project)
    let gitignore = try String(
      contentsOf: root.appending(path: ".crampet/.gitignore"), encoding: .utf8)
    #expect(gitignore == "local/\nenv/*.env\n")
  }

  @Test func theLatestGenerationsBaseModelWinsOnOneRuntime() async throws {
    let engine = try Self.engine(simulators: Self.simulators.filter { $0.name != "iPhone Air" })

    let project = try await engine.initProject(at: Self.appFolder())

    #expect(project.config.device.ios == .init(model: "iPhone 18", os: "27"))
  }

  @Test func aModelIsPinnedOnItsNewestRuntime() async throws {
    let project = try await Self.engine().initProject(at: Self.appFolder(), device: "iPhone 18")

    #expect(project.config.device.ios == .init(model: "iPhone 18", os: "27"))
  }

  @Test func theSchemeChoosesTheApp() async throws {
    let engine = try Self.engine(apps: ["App": [Self.app], "App Staging": [Self.staging]])

    let project = try await engine.initProject(at: Self.appFolder(), scheme: "App Staging")

    #expect(project.config.targets.ios?.bundleID == "com.example.app.staging")
    #expect(project.config.targets.ios?.configuration == "Staging")
  }

  @Test func aChosenTargetIsWrittenWithoutInspectingAgain() async throws {
    // No Xcode project: inspecting would fail with PROJECT_UNSUPPORTED.
    let root = try TestProjects.folder()

    let project = try await Self.engine().initProject(at: root, target: Self.target)

    #expect(project.config.targets.ios.map(AppTarget.ios) == Self.target)
    #expect(project.config.device.ios == .init(model: "iPhone Air", os: "27"))
  }

  @Test func anExistingProjectIsRefusedBeforeInspecting() async throws {
    // No Xcode project: inspecting would fail with PROJECT_UNSUPPORTED instead.
    let root = try TestProjects.project()

    let error = try await #require(throws: CrampetError.self) {
      try await Self.engine().initProject(at: root)
    }

    #expect(error.code == .invalidArguments)
    #expect(error.message.hasSuffix("is already a Crampet project"))
  }

  @Test func aModelNoSimulatorHasIsRefusedAndNothingIsWritten() async throws {
    let root = try Self.appFolder()

    let error = try await #require(throws: CrampetError.self) {
      try await Self.engine().initProject(at: root, device: "iPhone 99")
    }

    #expect(error.code == .deviceNotFound)
    #expect(error.message == "No available simulator is a `iPhone 99`")
    #expect(error.hint?.hasPrefix("Available: iPad Pro 13-inch (M5) (iOS 27.1), iPhone 17") == true)
    #expect(!FileManager.default.fileExists(atPath: root.appending(path: ".crampet").path()))
  }

  @Test func noSimulatorIsRefused() async throws {
    let unavailable = DeviceInfo(
      id: DeviceID("old"), name: "iPhone 17", osName: "iOS", osVersion: OSVersion([26]),
      state: .shutdown, isAvailable: false)

    let error = try await #require(throws: CrampetError.self) {
      try await Self.engine(simulators: [unavailable]).initProject(at: Self.appFolder())
    }

    #expect(error.code == .deviceNotFound)
    #expect(error.message == "No iPhone simulator is available")
    #expect(
      error.hint
        == "Install an iOS runtime in Xcode › Settings › Components, or with `xcodebuild -downloadPlatform iOS`."
    )
  }
}
