import CrampetPrimitives
import CrampetProjects
import Foundation
import Synchronization
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

/// Each test gets a project folder and an empty builds folder in a temporary directory.
final class XcodeBuildStrategyTests {
  let folder = FileManager.default.temporaryDirectory.appending(
    path: "crampet-app-build-\(UUID())", directoryHint: .isDirectory)
  var root: URL { folder.appending(path: "app", directoryHint: .isDirectory) }
  var builds: URL { folder.appending(path: "builds", directoryHint: .isDirectory) }
  let project: ProjectID = "test-project"
  let target = AppTarget.ios(
    .init(container: .project("App.xcodeproj"), scheme: "App", bundleID: "dev.crampet.app"))

  init() throws {
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
  }

  deinit {
    try? FileManager.default.removeItem(at: folder)
  }

  /// Pretends to be `xcodebuild build`: writes an app with `bundleID` and `code` into
  /// `-derivedDataPath`, after `before` sees the command.
  static func fakeXcodebuild(
    bundleID: String = "dev.crampet.app",
    code: @escaping @Sendable () -> String = {
      "code"
    }, before: @escaping @Sendable (ProcessCommand) throws -> Void = { _ in }
  ) -> FakeProcessRunner {
    FakeProcessRunner { command in
      try before(command)
      let app = URL(filePath: try command.argument(after: "-derivedDataPath")).appending(
        path: "Build/Products/Debug-iphonesimulator/App.app")
      try FileManager.default.createDirectory(at: app, withIntermediateDirectories: true)
      try PropertyListSerialization.data(
        fromPropertyList: ["CFBundleIdentifier": bundleID], format: .xml, options: 0
      ).write(to: app.appending(path: "Info.plist"))
      try Data(code().utf8).write(to: app.appending(path: "App.debug.dylib"))
      return .init()
    }
  }

  func strategy(_ runner: FakeProcessRunner) -> XcodeBuildStrategy {
    XcodeBuildStrategy(buildsRoot: builds, runner: runner)
  }

  @Test func buildsIntoTheCheckoutsDerivedData() async throws {
    let runner = Self.fakeXcodebuild()
    let build = try await strategy(runner).build(target, of: project, at: root, force: false)

    let command = try #require(runner.commands.first)
    let arguments = command.arguments
    let derivedData = try command.argument(after: "-derivedDataPath")
    #expect(derivedData.hasPrefix(builds.appending(path: project.rawValue).path()))
    #expect(
      arguments == [
        "xcodebuild", "build", "-quiet",
        "-project", root.appending(path: "App.xcodeproj").path(percentEncoded: false),
        "-scheme", "App", "-configuration", "Debug",
        "-destination", "generic/platform=iOS Simulator", "-derivedDataPath", derivedData,
        "-skipMacroValidation", "-skipPackagePluginValidation",
        "ARCHS=\(XcodeBuildStrategy.hostArchitecture)", "CODE_SIGNING_ALLOWED=NO",
      ])
    #expect(build.target == target)
    let app = URL(filePath: derivedData).appending(
      path: "Build/Products/Debug-iphonesimulator/App.app", directoryHint: .isDirectory)
    #expect(build.artifact.path(percentEncoded: false) == app.path(percentEncoded: false))
    #expect(build.fingerprint.count == 16)
    #expect(build.fingerprint.allSatisfy { $0.isHexDigit })
  }

  @Test func fingerprintIsTheBuiltApp() async throws {
    let code = Mutex("v1")
    let runner = Self.fakeXcodebuild(code: { code.withLock { $0 } })
    let strategy = strategy(runner)

    let first = try await strategy.build(target, of: project, at: root, force: false)
    let again = try await strategy.build(target, of: project, at: root, force: false)
    #expect(again.fingerprint == first.fingerprint, "the same app is the same fingerprint")
    #expect(again.artifact == first.artifact)
    #expect(runner.commands.count == 2, "Xcode decides what's up to date")

    code.withLock { $0 = "v2" }
    let changed = try await strategy.build(target, of: project, at: root, force: false)
    #expect(changed.fingerprint != first.fingerprint, "the debug dylib's code counts")
  }

  @Test func eachCheckoutHasItsOwnDerivedData() async throws {
    let runner = Self.fakeXcodebuild()
    let other = folder.appending(path: "worktree", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)

    let first = try await strategy(runner).build(target, of: project, at: root, force: false)
    let second = try await strategy(runner).build(target, of: project, at: other, force: false)
    #expect(first.artifact != second.artifact)
    #expect(first.fingerprint == second.fingerprint, "the same app, built twice")
  }

  @Test func forceBuildsFromClean() async throws {
    let runner = Self.fakeXcodebuild()
    let strategy = strategy(runner)
    _ = try await strategy.build(target, of: project, at: root, force: false)
    let derivedData = try #require(runner.commands.first).argument(after: "-derivedDataPath")
    let marker = URL(filePath: derivedData).appending(path: "Build/leftover")
    try Data().write(to: marker)

    _ = try await strategy.build(target, of: project, at: root, force: false)
    #expect(FileManager.default.fileExists(atPath: marker.path), "incremental keeps the output")
    _ = try await strategy.build(target, of: project, at: root, force: true)
    #expect(!FileManager.default.fileExists(atPath: marker.path), "force starts from clean")
    let folder = URL(filePath: derivedData).deletingLastPathComponent()
    #expect(
      try FileManager.default.contentsOfDirectory(atPath: folder.path)
        .allSatisfy { !$0.contains(".discarded-") }, "the old DerivedData is deleted")
  }

  @Test func deletesDerivedDataACrashLeftAside() async throws {
    let runner = Self.fakeXcodebuild()
    let strategy = strategy(runner)
    _ = try await strategy.build(target, of: project, at: root, force: false)
    let derivedData = URL(
      filePath: try #require(runner.commands.first).argument(after: "-derivedDataPath"))
    let leftover = derivedData.deletingLastPathComponent().appending(
      path: "\(derivedData.lastPathComponent).discarded-crashed/Build")
    try FileManager.default.createDirectory(at: leftover, withIntermediateDirectories: true)

    _ = try await strategy.build(target, of: project, at: root, force: false)
    #expect(!FileManager.default.fileExists(atPath: leftover.deletingLastPathComponent().path))
  }

  @Test func buildsOfOneCheckoutTakeTurns() async throws {
    let running = Mutex((now: 0, most: 0))
    let runner = Self.fakeXcodebuild(before: { _ in
      running.withLock {
        $0.now += 1
        $0.most = max($0.most, $0.now)
      }
      Thread.sleep(forTimeInterval: 0.2)
      running.withLock { $0.now -= 1 }
    })
    let (strategy, target, project, root) = (strategy(runner), target, project, root)
    async let first = strategy.build(target, of: project, at: root, force: false)
    async let second = strategy.build(target, of: project, at: root, force: false)
    _ = try await (first, second)
    #expect(running.withLock { $0.most } == 1)
    #expect(runner.commands.count == 2)
  }

  @Test func buildPrunesCheckoutsWhoseRootIsGone() async throws {
    let runner = Self.fakeXcodebuild()
    let worktree = folder.appending(path: "worktree", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: worktree, withIntermediateDirectories: true)
    let strategy = strategy(runner)
    let removed = try await strategy.build(target, of: project, at: worktree, force: false)
    let kept = try await strategy.build(target, of: project, at: root, force: false)
    #expect(FileManager.default.fileExists(atPath: removed.artifact.path))

    try FileManager.default.removeItem(at: worktree)
    let again = try await strategy.build(target, of: project, at: root, force: false)

    #expect(!FileManager.default.fileExists(atPath: removed.artifact.path))
    #expect(again.artifact == kept.artifact)
    #expect(FileManager.default.fileExists(atPath: again.artifact.path))
    let folder = builds.appending(path: project.rawValue)
    let left = try FileManager.default.contentsOfDirectory(atPath: folder.path())
    #expect(left.count == 3, "the DerivedData, lock and root record of the one checkout: \(left)")
  }

  @Test func failedBuildKeepsOtherCheckoutsAsTheyAre() async throws {
    let worktree = folder.appending(path: "worktree", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: worktree, withIntermediateDirectories: true)
    let removed = try await strategy(Self.fakeXcodebuild()).build(
      target, of: project, at: worktree, force: false)
    try FileManager.default.removeItem(at: worktree)

    let failing = FakeProcessRunner { _ in .init(exitCode: 65, stderr: "error") }
    _ = await #expect(throws: CrampetError.self) {
      try await self.strategy(failing).build(target, of: project, at: root, force: false)
    }
    #expect(FileManager.default.fileExists(atPath: removed.artifact.path), "pruned after a build")
  }

  @Test func failedBuildIsBuildFailedWithTheLog() async throws {
    let failing = FakeProcessRunner { _ in
      .init(exitCode: 65, stderr: "error: cannot find 'Sesion' in scope")
    }
    let error = await #expect(throws: CrampetError.self) {
      try await self.strategy(failing).build(target, of: project, at: root, force: false)
    }
    #expect(error?.code == .buildFailed)
    #expect(error?.message.contains("scheme `App`") == true)
    let log = try #require(error?.hint?.replacing("Full log: ", with: ""))
    #expect(try String(contentsOfFile: log, encoding: .utf8).contains("'Sesion'"))

    _ = try await strategy(Self.fakeXcodebuild()).build(
      target, of: project, at: root, force: false)
    #expect(!FileManager.default.fileExists(atPath: log), "a good build drops the old log")
  }

  @Test func missingXcodeIsToolchainMissing() async throws {
    let runner = FakeProcessRunner { _ in
      .init(exitCode: 72, stderr: "xcrun: error: unable to find utility \"xcodebuild\"")
    }
    let error = await #expect(throws: CrampetError.self) {
      try await self.strategy(runner).build(target, of: project, at: root, force: false)
    }
    #expect(error?.code == .toolchainMissing)
  }

  @Test func appWithAnotherBundleIDIsBuildFailed() async throws {
    let runner = Self.fakeXcodebuild(bundleID: "dev.crampet.other")
    let error = await #expect(throws: CrampetError.self) {
      try await self.strategy(runner).build(target, of: project, at: root, force: false)
    }
    #expect(error?.code == .buildFailed)
    #expect(error?.message.contains("`App.app` (dev.crampet.other)") == true)
    #expect(error?.hint?.contains("bundleId") == true)
  }
}
