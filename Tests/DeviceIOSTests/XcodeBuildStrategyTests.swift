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
  /// `CONFIGURATION_BUILD_DIR`, after `before` sees the command.
  static func fakeXcodebuild(
    bundleID: String = "dev.crampet.app",
    code: @escaping @Sendable () -> String = {
      "code"
    }, before: @escaping @Sendable (ProcessCommand) throws -> Void = { _ in }
  ) -> FakeProcessRunner {
    FakeProcessRunner { command in
      try before(command)
      let products = try #require(
        command.arguments.first { $0.hasPrefix("CONFIGURATION_BUILD_DIR=") }?
          .dropFirst("CONFIGURATION_BUILD_DIR=".count))
      let app = URL(filePath: String(products)).appending(path: "App.app")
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
        "CONFIGURATION_BUILD_DIR="
          + URL(filePath: derivedData).appending(
            path: "Build/Products/Debug-iphonesimulator", directoryHint: .isDirectory
          ).path(percentEncoded: false),
      ])
    #expect(build.target == target)
    #expect(build.artifact.lastPathComponent == "App.app")
    #expect(
      !build.artifact.path(percentEncoded: false).hasPrefix(derivedData),
      "a copy, out of the DerivedData the next build rewrites")
    #expect(build.artifact.exists)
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
    #expect(marker.exists, "incremental keeps the output")
    _ = try await strategy.build(target, of: project, at: root, force: true)
    #expect(!marker.exists, "force starts from clean")
    let folder = URL(filePath: derivedData).deletingLastPathComponent()
    #expect(
      folder.entryNames.allSatisfy { !$0.contains(Checkout.discardedInfix) },
      "the old DerivedData is deleted")
  }

  @Test func deletesDerivedDataACrashLeftAside() async throws {
    let runner = Self.fakeXcodebuild()
    let strategy = strategy(runner)
    _ = try await strategy.build(target, of: project, at: root, force: false)
    let derivedData = URL(
      filePath: try #require(runner.commands.first).argument(after: "-derivedDataPath"))
    let leftover = derivedData.deletingLastPathComponent().appending(
      path: "\(derivedData.lastPathComponent)\(Checkout.discardedInfix)crashed/Build")
    try FileManager.default.createDirectory(at: leftover, withIntermediateDirectories: true)

    _ = try await strategy.build(target, of: project, at: root, force: false)
    #expect(!leftover.deletingLastPathComponent().exists)
  }

  @Test func buildsOfOneCheckoutTakeTurns() async throws {
    let running = Mutex((now: 0, most: 0))
    let runner = Self.fakeXcodebuild(before: { _ in
      running.withLock {
        $0.now += 1
        $0.most = max($0.most, $0.now)
      }
      Thread.sleep(forTimeInterval: 0.1)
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
    #expect(removed.artifact.exists)

    try FileManager.default.removeItem(at: worktree)
    let again = try await strategy.build(target, of: project, at: root, force: false)

    #expect(!removed.artifact.exists)
    #expect(kept.artifact.exists, "a build's copy stays for the caller")
    #expect(again.artifact.exists)
    let folder = builds.appending(path: project.rawValue)
    let left = folder.entryNames.sorted()
    #expect(
      left.count == 4, "the DerivedData, lock, root record and copies of the one checkout: \(left)")
  }

  @Test func failedBuildPrunesToo() async throws {
    let worktree = folder.appending(path: "worktree", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: worktree, withIntermediateDirectories: true)
    let removed = try await strategy(Self.fakeXcodebuild()).build(
      target, of: project, at: worktree, force: false)
    try FileManager.default.removeItem(at: worktree)

    let failing = FakeProcessRunner { _ in .init(exitCode: 65, stderr: "error") }
    _ = await #expect(throws: CrampetError.self) {
      try await self.strategy(failing).build(target, of: project, at: root, force: false)
    }
    #expect(!removed.artifact.exists, "pruning doesn't depend on how this build went")
  }

  @Test func pruningRunsWhileXcodeBuilds() async throws {
    let worktree = folder.appending(path: "worktree", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: worktree, withIntermediateDirectories: true)
    let removed = try await strategy(Self.fakeXcodebuild()).build(
      target, of: project, at: worktree, force: false)
    try FileManager.default.removeItem(at: worktree)

    let artifact = removed.artifact
    let seen = Mutex(true)
    let runner = Self.fakeXcodebuild(before: { _ in
      // Pruning started with the build and is quick here, so wait for it to finish.
      for _ in 0..<100 where artifact.exists { Thread.sleep(forTimeInterval: 0.05) }
      seen.withLock { $0 = artifact.exists }
    })
    _ = try await strategy(runner).build(target, of: project, at: root, force: false)
    #expect(!seen.withLock { $0 }, "it was gone before Xcode finished")
  }

  @Test func theAppOutlivesTheNextBuild() async throws {
    let runner = Self.fakeXcodebuild()
    let strategy = strategy(runner)
    let first = try await strategy.build(target, of: project, at: root, force: false)
    let second = try await strategy.build(target, of: project, at: root, force: true)

    #expect(first.artifact != second.artifact, "each build has a folder of its own")
    #expect(first.artifact.exists, "force deleted the DerivedData it came from")
    #expect(try first.artifact.fingerprint() == first.fingerprint)
    #expect(second.artifact.exists)
  }

  @Test func sweepsCopiesOfTheAppOlderThanADay() async throws {
    let runner = Self.fakeXcodebuild()
    let strategy = strategy(runner)
    let old = try await strategy.build(target, of: project, at: root, force: false)
    let recent = try await strategy.build(target, of: project, at: root, force: false)
    let oldFolder = old.artifact.deletingLastPathComponent()
    try FileManager.default.setAttributes(
      [.modificationDate: Date.now.addingTimeInterval(-25 * 3600)],
      ofItemAtPath: oldFolder.path(percentEncoded: false))

    let latest = try await strategy.build(target, of: project, at: root, force: false)
    #expect(!oldFolder.exists)
    #expect(recent.artifact.exists)
    #expect(latest.artifact.exists)
  }

  @Test func oneRootIsOneCheckoutHoweverItIsSpelled() throws {
    let bare = root.path(percentEncoded: false).dropLast()
    let spellings = [
      root, URL(filePath: String(bare)), URL(string: "file://" + bare)!,
      URL(string: "file://" + bare + "/")!, URL(fileURLWithPath: bare + "/"),
      folder.appending(path: "app/../app", directoryHint: .isDirectory),
    ]
    let names = Set(spellings.map { Checkout(root: $0, folder: builds).name })
    #expect(names.count == 1, "\(names)")
  }

  @Test func theAppIsFoundWhereTheBuildWasToldToPutIt() async throws {
    let runner = Self.fakeXcodebuild()
    let ios = ProjectConfig.IOSTarget(
      container: .project("App.xcodeproj"), scheme: "App", configuration: "Staging Release",
      bundleID: "dev.crampet.app")
    let build = try await strategy(runner).build(.ios(ios), of: project, at: root, force: false)
    let command = try #require(runner.commands.first)
    #expect(
      command.arguments.contains {
        $0.hasPrefix("CONFIGURATION_BUILD_DIR=")
          && $0.hasSuffix("/Build/Products/Staging Release-iphonesimulator/")
      })
    #expect(build.artifact.exists)
  }

  @Test func unreadableAppIsBuildFailedNotAFoundationError() async throws {
    let app = folder.appending(path: "Broken.app", directoryHint: .isDirectory)
    let secret = app.appending(path: "locked")
    try FileManager.default.createDirectory(at: app, withIntermediateDirectories: true)
    try Data("x".utf8).write(to: secret)
    try FileManager.default.setAttributes(
      [.posixPermissions: 0], ofItemAtPath: secret.path(percentEncoded: false))
    defer {
      try? FileManager.default.setAttributes(
        [.posixPermissions: 0o644], ofItemAtPath: secret.path(percentEncoded: false))
    }

    let error = #expect(throws: CrampetError.self) { try app.fingerprint() }
    #expect(error?.code == .buildFailed)
    #expect(error?.message.contains("locked") == true)
  }

  @Test func architectureFollowsTheHardwareNotTheBuildOfCrampet() {
    #expect(Architecture(arm64Hardware: true) == .arm64, "also for an x86_64 process in Rosetta")
    #expect(Architecture(arm64Hardware: false) == .x8664)
    #expect(XcodeBuildStrategy.hostArchitecture == Architecture.host.rawValue)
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
    #expect(!URL(filePath: log).exists, "a good build drops the old log")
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
