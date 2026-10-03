import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

struct DriverBuildTests {
  let root = FileManager.default.temporaryDirectory.appending(
    path: "crampet-driver-build-\(UUID())", directoryHint: .isDirectory)
  var sources: URL { root.appending(path: "repo", directoryHint: .isDirectory) }
  var cache: URL { root.appending(path: "cache", directoryHint: .isDirectory) }
  let xcode = Xcode(
    developerDirectory: URL(filePath: "/Applications/Xcode.app/Contents/Developer"),
    version: "27.0", buildVersion: "27A266a")

  init() throws {
    for (path, contents) in [
      "Package.swift": "// package",
      "drivers/ios/CrampetDriver.xcodeproj/project.pbxproj": "{}",
      "drivers/ios/CrampetDriverUITests/CrampetDriverUITests.swift": "// driver",
      "drivers/ios/README.md": "# readme",
      "drivers/ios/CrampetDriver.xcodeproj/xcuserdata/me.xcuserdatad/state": "ui state",
      "Sources/Driver/API/DriverCommand.swift": "// api",
    ] {
      try write(contents, to: path)
    }
  }

  func write(_ contents: String, to path: String) throws {
    let url = sources.appending(path: path)
    try FileManager.default.createDirectory(
      at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try contents.write(to: url, atomically: true, encoding: .utf8)
  }

  func cleanUp() {
    try? FileManager.default.removeItem(at: root)
  }

  /// Pretends to be `xcodebuild build-for-testing`: writes an .xctestrun into -derivedDataPath.
  static func fakeXcodebuild(exitCode: Int32 = 0) -> FakeProcessRunner {
    FakeProcessRunner { command in
      guard exitCode == 0 else {
        return .init(exitCode: exitCode, stderr: "error: Build input file cannot be found")
      }
      let arguments = command.arguments
      let derivedData = try #require(
        arguments.firstIndex(of: "-derivedDataPath").map { arguments[$0 + 1] })
      let products = URL(filePath: derivedData).appending(path: "Build/Products")
      try FileManager.default.createDirectory(
        at: products.appending(path: "Debug-iphonesimulator"), withIntermediateDirectories: true)
      try Data().write(
        to: products.appending(path: "CrampetDriver_CrampetDriver_iphonesimulator27.0.xctestrun"))
      return .init()
    }
  }

  @Test func sourceHashTracksDriverSourcesOnly() throws {
    defer { cleanUp() }
    let build = DriverBuild(sourceRoot: sources, cacheRoot: cache)
    let original = try build.sourceHash()
    #expect(original.count == 64)
    #expect(try build.sourceHash() == original, "stable")

    try write("# edited", to: "drivers/ios/README.md")
    try write("other", to: "drivers/ios/CrampetDriver.xcodeproj/xcuserdata/me.xcuserdatad/state")
    try write("unrelated", to: "Sources/Flows/Flow.swift")
    #expect(try build.sourceHash() == original, "docs, user state and other modules don't count")

    try write("// api v2", to: "Sources/Driver/API/DriverCommand.swift")
    let changed = try build.sourceHash()
    #expect(changed != original)

    try write("// driver v2", to: "drivers/ios/CrampetDriverUITests/CrampetDriverUITests.swift")
    #expect(try build.sourceHash() != changed)
    #expect(try build.cacheKey(xcode: xcode).hasPrefix("27A266a-"))
  }

  @Test func buildsOnceThenHitsTheCache() async throws {
    defer { cleanUp() }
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
    #expect(arguments.contains(cache.appending(path: "SourcePackages").path))

    let cacheEntries = try FileManager.default.contentsOfDirectory(atPath: cache.path)
    #expect(Set(cacheEntries) == [cold.cacheKey], "staging directory removed")
    let entry = try FileManager.default.contentsOfDirectory(
      atPath: cache.appending(path: cold.cacheKey).path)
    #expect(entry == ["Products"], "intermediates removed")

    let warm = try await build.build(xcode: xcode)
    #expect(warm.wasCached)
    #expect(warm.xctestrun == cold.xctestrun)
    #expect(runner.commands.count == 1)

    // A new Xcode build is a new key.
    let newXcode = Xcode(
      developerDirectory: xcode.developerDirectory, version: "27.1", buildVersion: "27B5")
    #expect(!(try await build.build(xcode: newXcode)).wasCached)
  }

  @Test func failedBuildIsBuildFailedWithTheLog() async throws {
    defer { cleanUp() }
    let build = DriverBuild(
      sourceRoot: sources, cacheRoot: cache, runner: Self.fakeXcodebuild(exitCode: 65))

    let error = await #expect(throws: CrampetError.self) { try await build.build(xcode: xcode) }
    #expect(error?.code == .buildFailed)
    #expect(error?.message.contains("Build input file cannot be found") == true)
    let log = try #require(error?.hint?.replacingOccurrences(of: "Full log: ", with: ""))
    #expect(try String(contentsOfFile: log, encoding: .utf8).contains("cannot be found"))
  }

  @Test func missingSourcesAreBuildFailed() async throws {
    let build = DriverBuild(sourceRoot: URL(filePath: "/nonexistent"), cacheRoot: cache)
    #expect { try build.sourceHash() } throws: { ($0 as? CrampetError)?.code == .buildFailed }
  }
}
