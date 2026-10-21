import CrampetPrimitives
import CrampetProcesses
import Foundation

/// Builds CrampetDriver (`build-for-testing`) into a cache and returns its `.xctestrun`.
///
/// The cache key is Crampet's version, the Xcode build version and a hash of the driver's sources
/// (D55): the app and the CLI of one version share a build, two versions never do, and a new Xcode
/// or any change to the driver, a module it compiles or its package pins triggers one rebuild.
/// Layout:
///
/// ```
/// <cacheRoot>/<version>/<xcode-build>/<source-hash>/Products/*.xctestrun, Debug-iphonesimulator/…
/// <cacheRoot>/<version>/<xcode-build>/<source-hash>.failed.log   the key's last failed build
/// <cacheRoot>/<version>/SourcePackages/   package clones, shared by the version's keys only, so
///                                         two versions building at once never share a checkout
/// ```
///
/// Only `Build/Products` is kept (an `.xctestrun` references its products relative to itself),
/// moved into place atomically so a crashed or concurrent build never leaves a half-written entry.
public struct DriverBuild: Sendable {
  public struct Product: Hashable, Sendable {
    public let xctestrun: URL
    public let cacheKey: String
    /// `true` when the cache already had this build.
    public let wasCached: Bool
  }

  /// Repo-shaped root holding `sourceFolders`, `project` and `manifest`.
  public let sourceRoot: URL
  public let cacheRoot: URL
  public let crampetVersion: String
  public let runner: any ProcessRunning
  public let timeout: Duration

  /// What the build reads below `sourceRoot`: the folders its key hashes (the driver project with
  /// its `Package.resolved`, and every module it compiles), the project inside them, and the
  /// manifest declaring those modules. `locateSources()` checks for the same.
  static let sourceFolders = [
    "drivers/ios", "packages/core/Sources/Driver", "packages/core/Sources/HTTP",
    "packages/core/Sources/Primitives",
  ]
  static let project = "drivers/ios/CrampetDriver.xcodeproj"
  static let manifest = "packages/core/Package.swift"

  /// `~/Library/Application Support/Crampet/driver`.
  public static var defaultCacheRoot: URL {
    URL.applicationSupportDirectory.appending(path: "Crampet/driver", directoryHint: .isDirectory)
  }

  public init(
    sourceRoot: URL,
    cacheRoot: URL = defaultCacheRoot,
    crampetVersion: String = Crampet.version,
    runner: some ProcessRunning = ProcessRunner(),
    timeout: Duration = .seconds(1200)
  ) {
    self.sourceRoot = sourceRoot
    self.cacheRoot = cacheRoot
    self.crampetVersion = crampetVersion
    self.runner = runner
    self.timeout = timeout
  }

  /// Returns the cached `.xctestrun` for this Xcode and these sources, building it first if needed.
  /// Throws `BUILD_FAILED` (with the log path as hint) when `xcodebuild` fails.
  public func build(xcode: Xcode? = nil) async throws -> Product {
    let xcode = if let xcode { xcode } else { try await Xcode.current(runner: runner) }
    let key = try cacheKey(xcode: xcode)
    let entry = cacheRoot.appending(path: key, directoryHint: .isDirectory)
    if let xctestrun = Self.xctestrun(in: entry) {
      return Product(xctestrun: xctestrun, cacheKey: key, wasCached: true)
    }

    let files = FileManager.default
    let parent = entry.deletingLastPathComponent()
    try files.createDirectory(at: parent, withIntermediateDirectories: true)
    let staging = parent.appending(
      path: ".\(entry.lastPathComponent).\(UUID().uuidString)", directoryHint: .isDirectory)
    defer { try? files.removeItem(at: staging) }
    let derivedData = staging.appending(path: "DerivedData", directoryHint: .isDirectory)

    let output = try await runner.xcodebuild(
      [
        "build-for-testing",
        "-project", sourceRoot.appending(path: Self.project).path,
        "-scheme", "CrampetDriver",
        "-destination", "generic/platform=iOS Simulator",
        "-derivedDataPath", derivedData.path,
        "-clonedSourcePackagesDirPath", sourcePackages.path,
        // The pins the key hashed, not whatever the shared clones last resolved: without it a build
        // could resolve newer packages, rewrite Package.resolved and cache them under the old key
        // (#157).
        "-onlyUsePackageVersionsFromResolvedFile",
        "-quiet",
      ],
      timeout: timeout,
      check: false
    )
    guard output.succeeded else {
      throw output.buildFailure(
        "CrampetDriver", writingLogTo: cacheRoot.appending(path: "\(key).failed.log"))
    }

    let products = staging.appending(path: "Products", directoryHint: .isDirectory)
    try files.moveItem(at: derivedData.appending(path: "Build/Products"), to: products)
    try files.removeItem(at: derivedData)
    guard Self.xctestrun(in: staging) != nil else {
      throw CrampetError(
        code: .buildFailed, message: "CrampetDriver built, but no .xctestrun was produced")
    }
    do {
      try files.moveItem(at: staging, to: entry)
    } catch {
      // Another build of the same key won the race; use it.
      guard Self.xctestrun(in: entry) != nil else { throw error }
    }
    guard let xctestrun = Self.xctestrun(in: entry) else {
      throw CrampetError(code: .internal, message: "Driver cache entry \(entry.path) is incomplete")
    }
    return Product(xctestrun: xctestrun, cacheKey: key, wasCached: false)
  }

  /// Where this version's builds clone the packages the driver depends on.
  var sourcePackages: URL {
    cacheRoot.appending(path: "\(crampetVersion)/SourcePackages", directoryHint: .isDirectory)
  }

  /// `<crampet-version>/<xcode-build>/<first 16 hex chars of the source hash>`, the entry's path
  /// below `cacheRoot`.
  public func cacheKey(xcode: Xcode) throws -> String {
    "\(crampetVersion)/\(xcode.buildVersion)/\(try sourceHash().prefix(16))"
  }

  /// SHA-256 over the relative path and contents of every file the driver build reads from this
  /// repo: `sourceFolders` and `Package.swift`. Ignores `xcuserdata`, `.DS_Store` and Markdown.
  public func sourceHash() throws -> String {
    let files = FileManager.default
    var paths = [Self.manifest]
    for directory in Self.sourceFolders {
      let url = sourceRoot.appending(path: directory, directoryHint: .isDirectory)
      guard url.isFolder,
        let enumerator = files.enumerator(
          at: url, includingPropertiesForKeys: [.isRegularFileKey], options: [])
      else {
        throw CrampetError(
          code: .buildFailed, message: "CrampetDriver sources not found at \(url.path)")
      }
      for case let file as URL in enumerator {
        if file.lastPathComponent == "xcuserdata" {
          enumerator.skipDescendants()
          continue
        }
        guard (try? file.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true,
          file.lastPathComponent != ".DS_Store", file.pathExtension != "md"
        else { continue }
        paths.append(directory + "/" + file.path(relativeTo: url))
      }
    }

    return try sourceRoot.contentHash(of: paths).hex
  }

  private static func xctestrun(in entry: URL) -> URL? {
    entry.appending(path: "Products", directoryHint: .isDirectory).xctestrunFile
  }
}

extension URL {
  /// The path below `directory`, which must contain this file: `CrampetDriverUITests/Foo.swift`.
  fileprivate func path(relativeTo directory: URL) -> String {
    let base = directory.standardizedFileURL.resolvingSymlinksInPath().pathComponents
    let full = standardizedFileURL.resolvingSymlinksInPath().pathComponents
    return full.dropFirst(base.count).joined(separator: "/")
  }
}
