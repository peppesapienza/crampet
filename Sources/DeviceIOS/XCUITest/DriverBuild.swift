import CrampetPrimitives
import CrampetProcesses
import CryptoKit
import Foundation

/// Builds CrampetDriver (`build-for-testing`) into a cache and returns its `.xctestrun`.
///
/// The cache key is the Xcode build version plus a hash of the driver's sources, so a new Xcode or
/// any change to the driver or the `Driver` module triggers one rebuild and everything else is a
/// cache hit. Layout:
///
/// ```
/// <cacheRoot>/<xcode-build>-<source-hash>/Products/*.xctestrun, Debug-iphonesimulator/…
/// <cacheRoot>/SourcePackages/     package clones shared by all keys
/// <cacheRoot>/<key>.failed.log    output of the last failed build for that key
/// ```
///
/// Only `Build/Products` is kept (an `.xctestrun` references its products relative to itself), and
/// it is moved into place atomically, so a crashed or concurrent build never leaves a half-written
/// entry.
public struct DriverBuild<Runner: ProcessRunning>: Sendable {
  public struct Product: Hashable, Sendable {
    public let xctestrun: URL
    public let cacheKey: String
    /// `true` when the cache already had this build.
    public let wasCached: Bool
  }

  /// Repo-shaped root containing `drivers/ios` and `Sources/Driver` (and `Package.swift`).
  public let sourceRoot: URL
  public let cacheRoot: URL
  public let runner: Runner
  public let timeout: Duration

  /// `~/Library/Application Support/Crampet/drivers/ios`.
  public static var defaultCacheRoot: URL {
    URL.applicationSupportDirectory.appending(
      path: "Crampet/drivers/ios", directoryHint: .isDirectory)
  }

  public init(
    sourceRoot: URL,
    cacheRoot: URL = defaultCacheRoot,
    runner: Runner,
    timeout: Duration = .seconds(1200)
  ) {
    self.sourceRoot = sourceRoot
    self.cacheRoot = cacheRoot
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
    try files.createDirectory(at: cacheRoot, withIntermediateDirectories: true)
    let staging = cacheRoot.appending(
      path: ".\(key).\(UUID().uuidString)", directoryHint: .isDirectory)
    defer { try? files.removeItem(at: staging) }
    let derivedData = staging.appending(path: "DerivedData", directoryHint: .isDirectory)

    let output = try await runner.run(
      .xcrun([
        "xcodebuild", "build-for-testing",
        "-project", sourceRoot.appending(path: "drivers/ios/CrampetDriver.xcodeproj").path,
        "-scheme", "CrampetDriver",
        "-destination", "generic/platform=iOS Simulator",
        "-derivedDataPath", derivedData.path,
        "-clonedSourcePackagesDirPath", cacheRoot.appending(path: "SourcePackages").path,
        "-quiet",
      ]),
      timeout: timeout,
      check: false
    )
    guard output.succeeded else {
      let log = cacheRoot.appending(path: "\(key).failed.log")
      try? (output.stdout + output.stderr).write(to: log)
      throw CrampetError(
        code: .buildFailed,
        message: "Building CrampetDriver failed: \(output.failure.message)",
        hint: "Full log: \(log.path)"
      )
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

  /// `<xcode-build>-<first 16 hex chars of the source hash>`.
  public func cacheKey(xcode: Xcode) throws -> String {
    "\(xcode.buildVersion)-\(try sourceHash().prefix(16))"
  }

  /// SHA-256 over the relative path and contents of every file the driver build reads from this
  /// repo: `drivers/ios`, `Sources/Driver` and `Package.swift` (which declares the `Driver`
  /// module). Ignores `xcuserdata`, `.DS_Store` and Markdown.
  public func sourceHash() throws -> String {
    let files = FileManager.default
    var paths: [String] = ["Package.swift"]
    for directory in ["drivers/ios", "Sources/Driver"] {
      let url = sourceRoot.appending(path: directory, directoryHint: .isDirectory)
      var isDirectory: ObjCBool = false
      guard files.fileExists(atPath: url.path, isDirectory: &isDirectory), isDirectory.boolValue,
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

    var hasher = SHA256()
    for path in paths.sorted() {
      hasher.update(data: Data(path.utf8))
      hasher.update(data: Data([0]))
      hasher.update(data: try Data(contentsOf: sourceRoot.appending(path: path)))
      hasher.update(data: Data([0]))
    }
    return hasher.finalize().map { String(format: "%02x", $0) }.joined()
  }

  private static func xctestrun(in entry: URL) -> URL? {
    let products = entry.appending(path: "Products", directoryHint: .isDirectory)
    let names = (try? FileManager.default.contentsOfDirectory(atPath: products.path)) ?? []
    return names.filter { $0.hasSuffix(".xctestrun") }.sorted().first.map {
      products.appending(path: $0)
    }
  }
}

extension DriverBuild where Runner == ProcessRunner {
  public init(
    sourceRoot: URL, cacheRoot: URL = defaultCacheRoot, timeout: Duration = .seconds(1200)
  ) {
    self.init(
      sourceRoot: sourceRoot, cacheRoot: cacheRoot, runner: ProcessRunner(), timeout: timeout)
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
