import CrampetPrimitives
import CrampetProcesses
import CrampetProjects
import Foundation

/// The `BuildStrategy` port on `xcodebuild`: builds an iOS target for the simulator, unsigned, and
/// leaves knowing what changed to Xcode's incremental build (D47).
///
/// Each checkout of a project builds into its own DerivedData under `<buildsRoot>/<projectId>/`,
/// kept between builds, so a build with nothing to do takes about a second. A lock serialises
/// builds of one checkout across processes (the app and the CLI), since Xcode can't share a build
/// database. A build hands out a copy of the `.app` (D48), and its fingerprint is a hash of that
/// copy.
public struct XcodeBuildStrategy: BuildStrategy {
  /// `~/Library/Application Support/Crampet/builds`.
  public static var defaultBuildsRoot: URL {
    URL.applicationSupportDirectory.appending(path: "Crampet/builds", directoryHint: .isDirectory)
  }

  /// What every build passes: no signing (the simulator doesn't need it, CI has no identity), only
  /// this Mac's architecture (a generic destination builds both otherwise, at nearly twice the
  /// time), and no prompt to trust a package's macros and plugins, which a CLI build can't answer.
  static let buildArguments = [
    "-skipMacroValidation", "-skipPackagePluginValidation",
    "ARCHS=\(hostArchitecture)", "CODE_SIGNING_ALLOWED=NO",
  ]

  static var hostArchitecture: String { Architecture.host.rawValue }

  /// How long a copy of an app, which a build hands out, is kept for the caller to install.
  static let appsKeptFor = Duration.seconds(24 * 3600)

  /// How long a checkout that still exists may go unbuilt before its DerivedData is removed.
  static let pruneAfter = Duration.seconds(30 * 24 * 3600)

  public let buildsRoot: URL
  public let runner: any ProcessRunning
  /// How long one build may take: an hour covers a large app's clean build.
  public let timeout: Duration

  public init(
    buildsRoot: URL = defaultBuildsRoot, runner: some ProcessRunning = ProcessRunner(),
    timeout: Duration = .seconds(3600)
  ) {
    self.buildsRoot = buildsRoot
    self.runner = runner
    self.timeout = timeout
  }

  /// Builds `target` in the checkout's DerivedData and returns a clone of its `.app` that the next
  /// build can't change (D48). The other checkouts are pruned while Xcode builds.
  public func build(_ target: AppTarget, of project: ProjectID, at root: URL, force: Bool)
    async throws -> Build
  {
    let ios =
      switch target {
      case .ios(let ios): ios
      }
    let folder = buildsRoot.appending(path: project.rawValue, directoryHint: .isDirectory)
    let checkout = Checkout(root: root, folder: folder)
    let app = try await checkout.lock.withExclusiveLock {
      checkout.recordBuild()
      if force {
        checkout.discardDerivedData()
      }
      // What's discarded (now, or by a build that crashed) has a name of its own.
      async let deleted: Void = BlockingWork.run(.utility) {
        checkout.deleteDiscarded()
        checkout.deleteOldApps(olderThan: Self.appsKeptFor)
      }
      // Whether this build works doesn't matter to the others' pruning.
      async let pruned: Void = checkout.pruneOthers(unusedFor: Self.pruneAfter)
      let output = try await runner.xcodebuild(
        ["build", "-quiet"] + ios.container.xcodebuildArguments(root: root)
          + [
            "-scheme", ios.scheme, "-configuration", ios.configuration,
            "-destination", "generic/platform=iOS Simulator",
            "-derivedDataPath", checkout.derivedData.path(percentEncoded: false),
          ] + Self.buildArguments
          + [
            "CONFIGURATION_BUILD_DIR="
              + checkout.products(configuration: ios.configuration).path(percentEncoded: false)
          ],
        timeout: timeout, check: false)
      guard output.succeeded else {
        throw output.buildFailure("scheme `\(ios.scheme)`", writingLogTo: checkout.failedLog)
      }
      try? FileManager.default.removeItem(at: checkout.failedLog)
      let app = try await BlockingWork.run { try checkout.cloneApp(checkout.app(ios)) }
      try? await deleted
      await pruned
      return app
    }
    let fingerprint = try await BlockingWork.run { try app.fingerprint() }
    return Build(target: target, fingerprint: fingerprint, artifact: app, createdAt: .now)
  }
}

extension URL {
  /// SHA-256 over the relative path and bytes of every file in this bundle, as 16 hex digits.
  /// The whole bundle, as a Debug build's code is in `<App>.debug.dylib`, not the executable, and
  /// a resource can change what a run sees too.
  ///
  /// - Throws: `BUILD_FAILED` when the bundle can't be read.
  func fingerprint() throws -> String {
    guard let enumerator = FileManager.default.enumerator(atPath: path(percentEncoded: false))
    else {
      throw CrampetError(code: .buildFailed, message: "Can't read `\(path(percentEncoded: false))`")
    }
    var files: [String] = []
    while let file = enumerator.nextObject() as? String {
      if enumerator.fileAttributes?[.type] as? FileAttributeType == .typeRegular {
        files.append(file)
      }
    }
    return try contentHash(of: files).shortHex
  }
}
