import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

/// Each test gets fake driver sources and an empty cache in a temporary directory.
final class DriverBuildTests {
  let root = FileManager.default.temporaryDirectory.appending(
    path: "crampet-driver-build-\(UUID())", directoryHint: .isDirectory)
  var sources: URL { root.appending(path: "repo", directoryHint: .isDirectory) }
  var cache: URL { root.appending(path: "cache", directoryHint: .isDirectory) }
  let xcode = Xcode.xcode27

  init() throws {
    for (path, contents) in [
      "packages/core/Package.swift": "// package",
      "drivers/ios/CrampetDriver.xcodeproj/project.pbxproj": "{}",
      "drivers/ios/CrampetDriverUITests/CrampetDriverUITests.swift": "// driver",
      "drivers/ios/README.md": "# readme",
      "drivers/ios/CrampetDriver.xcodeproj/xcuserdata/me.xcuserdatad/state": "ui state",
      "packages/core/Sources/Driver/API/DriverCommand.swift": "// api",
      "packages/core/Sources/HTTP/HTTPServer.swift": "// http",
      "packages/core/Sources/Primitives/CrampetError.swift": "// primitives",
    ] {
      try write(contents, to: path)
    }
  }

  func write(_ contents: String, to path: String) throws {
    try sources.write(contents, to: path)
  }

  deinit {
    try? FileManager.default.removeItem(at: root)
  }

  /// Pretends to be `xcodebuild build-for-testing`: writes an .xctestrun into -derivedDataPath.
  static func fakeXcodebuild(exitCode: Int32 = 0) -> FakeProcessRunner {
    FakeProcessRunner { command in
      guard exitCode == 0 else {
        return .init(exitCode: exitCode, stderr: "error: Build input file cannot be found")
      }
      let products = URL(filePath: try command.argument(after: "-derivedDataPath"))
        .appending(path: "Build/Products")
      try FileManager.default.createDirectory(
        at: products.appending(path: "Debug-iphonesimulator"), withIntermediateDirectories: true)
      try Data().write(
        to: products.appending(path: "CrampetDriver_CrampetDriver_iphonesimulator27.0.xctestrun"))
      return .init()
    }
  }

  /// Everything the driver compiles or pins counts (#157); other modules don't.
  @Test func sourceHashTracksDriverSourcesOnly() throws {
    let build = DriverBuild(sourceRoot: sources, cacheRoot: cache)
    let original = try build.sourceHash()
    #expect(original.count == 64)
    #expect(try build.sourceHash() == original, "stable")

    try write("# edited", to: "drivers/ios/README.md")
    try write("other", to: "drivers/ios/CrampetDriver.xcodeproj/xcuserdata/me.xcuserdatad/state")
    try write("unrelated", to: "packages/core/Sources/Flows/Flow.swift")
    #expect(try build.sourceHash() == original, "docs, user state and other modules don't count")

    try write("// api v2", to: "packages/core/Sources/Driver/API/DriverCommand.swift")
    let changed = try build.sourceHash()
    #expect(changed != original)

    var previous = changed
    for (path, contents) in [
      "packages/core/Sources/HTTP/HTTPServer.swift": "// http v2",
      "packages/core/Sources/Primitives/CrampetError.swift": "// primitives v2",
      "drivers/ios/CrampetDriver.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved":
        "{}",
    ] {
      try write(contents, to: path)
      let next = try build.sourceHash()
      #expect(next != previous, "\(path) counts")
      previous = next
    }

    try write("// driver v2", to: "drivers/ios/CrampetDriverUITests/CrampetDriverUITests.swift")
    let latest = try build.sourceHash()
    #expect(latest != previous)
    #expect(try build.cacheKey(xcode: xcode) == "\(Crampet.version)/27A266a/\(latest.prefix(16))")
  }

  @Test func buildsOnceThenHitsTheCache() async throws {
    let runner = Self.fakeXcodebuild()
    let build = DriverBuild(sourceRoot: sources, cacheRoot: cache, runner: runner)

    let cold = try await build.build(xcode: xcode)
    #expect(!cold.wasCached)
    #expect(cold.cacheKey == (try build.cacheKey(xcode: xcode)))
    #expect(cold.xctestrun.path.hasPrefix(cache.appending(path: cold.cacheKey).path))
    #expect(FileManager.default.fileExists(atPath: cold.xctestrun.path))

    let arguments = try #require(runner.commands.first?.arguments)
    #expect(arguments.starts(with: ["xcodebuild", "build-for-testing", "-project"]))
    #expect(arguments.contains(sources.appending(path: "drivers/ios/CrampetDriver.xcodeproj").path))
    #expect(arguments.contains("generic/platform=iOS Simulator"))
    #expect(arguments.contains(cache.appending(path: "\(Crampet.version)/SourcePackages").path))
    #expect(arguments.contains("-onlyUsePackageVersionsFromResolvedFile"), "the hashed pins only")

    let entry = cache.appending(path: cold.cacheKey)
    #expect(entry.deletingLastPathComponent().entryNames == [entry.lastPathComponent], "no staging")
    #expect(entry.entryNames == ["Products"], "intermediates removed")

    let warm = try await build.build(xcode: xcode)
    #expect(warm.wasCached)
    #expect(warm.xctestrun == cold.xctestrun)
    #expect(runner.commands.count == 1)

    // A new Xcode build is a new key.
    let newXcode = Xcode(
      developerDirectory: xcode.developerDirectory, version: "27.1", buildVersion: "27B5")
    #expect(!(try await build.build(xcode: newXcode)).wasCached)
  }

  /// The app and the CLI of one version share a build; another version builds its own (D55).
  @Test func aNewCrampetVersionIsANewKey() async throws {
    let runner = Self.fakeXcodebuild()
    let current = DriverBuild(sourceRoot: sources, cacheRoot: cache, runner: runner)
    let next = DriverBuild(
      sourceRoot: sources, cacheRoot: cache, crampetVersion: "9.9.9", runner: runner)
    #expect(try current.cacheKey(xcode: xcode).hasPrefix("\(Crampet.version)/"))
    #expect(try next.cacheKey(xcode: xcode).hasPrefix("9.9.9/27A266a/"))

    #expect(!(try await current.build(xcode: xcode)).wasCached)
    #expect(!(try await next.build(xcode: xcode)).wasCached)
    #expect(try await current.build(xcode: xcode).wasCached)
    #expect(runner.commands.count == 2)
    #expect(Set(cache.entryNames) == [Crampet.version, "9.9.9"])
  }

  @Test func failedBuildIsBuildFailedWithTheLog() async throws {
    let build = DriverBuild(
      sourceRoot: sources, cacheRoot: cache, runner: Self.fakeXcodebuild(exitCode: 65))

    let error = await #expect(throws: CrampetError.self) { try await build.build(xcode: xcode) }
    #expect(error?.code == .buildFailed)
    #expect(error?.message.contains("Build input file cannot be found") == true)
    let log = try #require(error?.hint?.replacing("Full log: ", with: ""))
    #expect(log.hasSuffix("\(try build.cacheKey(xcode: xcode)).failed.log"))
    #expect(try String(contentsOfFile: log, encoding: .utf8).contains("cannot be found"))
  }

  @Test func missingSourcesAreBuildFailed() {
    let build = DriverBuild(sourceRoot: URL(filePath: "/nonexistent"), cacheRoot: cache)
    let error = #expect(throws: CrampetError.self) { try build.sourceHash() }
    #expect(error?.code == .buildFailed)
  }
}
