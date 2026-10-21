import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetEngine

/// `build` hands the config's target and the checkout to the build strategy (D47).
struct EngineBuildTests {
  @Test func buildsTheConfigsTargetInTheCheckout() async throws {
    let builds = FakeBuildStrategy()
    let engine = try TestProjects.engine(adapters: .fake(builds: builds))
    let project = try await engine.openProject(at: TestProjects.project())

    let build = try await engine.build(project, platform: .ios, force: true)

    #expect(
      builds.received == [
        .init(
          target: .ios(try #require(project.config.targets.ios)), project: project.id,
          root: project.root, force: true)
      ])
    #expect(build.fingerprint == "0123456789abcdef")
  }

  @Test func aPlatformWithoutATargetIsUnsupported() async throws {
    let builds = FakeBuildStrategy()
    let engine = try TestProjects.engine(adapters: .fake(builds: builds))
    let project = try await engine.openProject(at: TestProjects.project())

    let error = try await #require(throws: CrampetError.self) {
      try await engine.build(project, platform: .android, force: false)
    }

    #expect(error.code == .unsupported)
    #expect(error.message == "crampet.yaml has no android target")
    #expect(builds.received.isEmpty)
  }

  @Test func aCheckoutThatMovedIsRefused() async throws {
    let engine = try TestProjects.engine(adapters: .fake())
    let root = try TestProjects.project()
    let project = try await engine.openProject(at: root)
    try FileManager.default.removeItem(at: root.appending(path: ".crampet"))

    let error = try await #require(throws: CrampetError.self) {
      try await engine.build(project, platform: .ios, force: false)
    }

    #expect(error.code == .invalidArguments)
  }
}
