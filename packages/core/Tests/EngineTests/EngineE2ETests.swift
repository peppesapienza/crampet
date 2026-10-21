import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetEngine

/// `crampet init`, `inspect` and `build` on a copy of the fixture, with the real `xcodebuild` and
/// `simctl` (no simulator boots). `CRAMPET_E2E=1 swift test --filter EngineE2ETests`.
@Suite(.enabled(if: ProcessInfo.processInfo.environment["CRAMPET_E2E"] == "1"))
struct EngineE2ETests {
  static let fixture = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
    .appending(path: "fixtures/sample-ios-app", directoryHint: .isDirectory)

  @Test func initInspectAndBuildACopyOfTheFixture() async throws {
    let root = try TestProjects.folder()
    for item in ["SampleApp", "SampleApp.xcodeproj"] {
      try FileManager.default.copyItem(
        at: Self.fixture.appending(path: item), to: root.appending(path: item))
    }
    let engine = try TestProjects.engine()

    let descriptor = try await engine.inspect(at: root)
    let project = try await engine.initProject(at: root)

    #expect(
      try descriptor.target()
        == .ios(
          .init(
            container: .project("SampleApp.xcodeproj"), scheme: "SampleApp",
            bundleID: "dev.crampet.fixtures.sampleapp")))
    #expect(project.config.targets.ios.map(AppTarget.ios) == descriptor.targets.first)
    #expect(project.config.device.ios?.model.hasPrefix("iPhone") == true)
    #expect(try await engine.openProject(at: root) == project)

    let build = try await engine.build(project, platform: .ios, force: false)
    let again = try await engine.build(project, platform: .ios, force: false)

    #expect(build.artifact.lastPathComponent == "SampleApp.app")
    #expect(FileManager.default.fileExists(atPath: build.artifact.path(percentEncoded: false)))
    #expect(build.fingerprint.count == 16)
    #expect(again.fingerprint == build.fingerprint)
  }
}
