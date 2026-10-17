import CrampetPrimitives
import CrampetProjects
import CryptoKit
import Foundation

/// Where one checkout of a project builds, named after a hash of its root's path, so two worktrees
/// of a project never share a build database. In the project's folder:
///
/// ```
/// <checkout>/                    its DerivedData
/// <checkout>.lock                held while it builds, or while pruning removes it
/// <checkout>.root                its root's path; written on every build, so dated by the last
/// <checkout>.failed.log          the output of its last build, if that failed
/// <checkout>.apps/<uuid>/        the copies of the app that builds handed out, each its own
///                                folder, swept once they are a day old
/// <checkout>.discarded-<uuid>/   a DerivedData `force` moved aside, deleted while the next
///                                build runs
/// ```
struct Checkout: Sendable {
  static let nameLength = SHA256.Digest.shortHexLength
  static let lockSuffix = ".lock"
  static let rootSuffix = ".root"
  static let failedLogSuffix = ".failed.log"
  static let appsSuffix = ".apps"
  static let discardedInfix = ".discarded-"

  let folder: URL
  /// A hash of the root's path, 16 hex digits: what the checkout's files are named after.
  let name: String
  /// The root's resolved path, for `recordBuild`; `nil` for a checkout found by its files.
  private let rootPath: String?

  init(root: URL, folder: URL) {
    let path = root.canonicalPath
    self.init(name: SHA256.hash(data: Data(path.utf8)).shortHex, folder: folder, rootPath: path)
  }

  init(name: String, folder: URL) {
    self.init(name: name, folder: folder, rootPath: nil)
  }

  /// The checkout `file`, an entry of a project's folder, belongs to, if it's one of ours: its
  /// DerivedData, lock, root record, log, or a DerivedData moved aside.
  init?(file: String, in folder: URL) {
    let name = String(file.prefix(Self.nameLength))
    let rest = String(file.dropFirst(Self.nameLength))
    let isOurs =
      rest.isEmpty
      || [Self.lockSuffix, Self.rootSuffix, Self.failedLogSuffix, Self.appsSuffix].contains(rest)
      || rest.hasPrefix(Self.discardedInfix)
    guard name.count == Self.nameLength, name.allSatisfy(\.isHexDigit), isOurs else { return nil }
    self.init(name: name, folder: folder)
  }

  private init(name: String, folder: URL, rootPath: String?) {
    self.folder = folder
    self.name = name
    self.rootPath = rootPath
  }

  var derivedData: URL { folder.appending(path: name, directoryHint: .isDirectory) }
  var lock: URL { folder.appending(path: name + Self.lockSuffix) }
  /// The checkout's root and, by when it was last written, when the checkout was last built.
  var rootRecord: URL { folder.appending(path: name + Self.rootSuffix) }
  var failedLog: URL { folder.appending(path: name + Self.failedLogSuffix) }
  /// The copies of the app that builds of this checkout handed out (D48).
  var apps: URL { folder.appending(path: name + Self.appsSuffix, directoryHint: .isDirectory) }
  var discardedPrefix: String { name + Self.discardedInfix }

  /// Notes that the checkout is being built now, for pruning to read. Call it holding the lock.
  /// Best effort: without the record, the checkout is pruned only by age.
  func recordBuild() {
    guard let rootPath else { return }
    try? Data(rootPath.utf8).write(to: rootRecord)
  }

  /// Moves the DerivedData aside, which is instant on one volume, for `deleteDiscarded` to
  /// delete; the next build starts from clean.
  func discardDerivedData() {
    try? FileManager.default.moveItem(
      at: derivedData, to: folder.appending(path: discardedPrefix + UUID().uuidString))
  }

  /// Deletes every DerivedData this checkout moved aside, which can take seconds each.
  func deleteDiscarded() {
    let files = FileManager.default
    for name in folder.entryNames where name.hasPrefix(discardedPrefix) {
      try? files.removeItem(at: folder.appending(path: name))
    }
  }

  /// What a build gets as `CONFIGURATION_BUILD_DIR` (Xcode's default folder), so a project that
  /// sets its own products folder still builds where `app(_:)` looks.
  func products(configuration: String) -> URL {
    derivedData.appending(
      path: "Build/Products/\(configuration)-iphonesimulator", directoryHint: .isDirectory)
  }

  /// The app `target` built: the one in the configuration's products with the target's bundle id.
  func app(_ target: ProjectConfig.IOSTarget) throws -> URL {
    let products = products(configuration: target.configuration)
    let apps = products.entryNames.filter { $0.hasSuffix(".app") }.sorted().map {
      products.appending(path: $0, directoryHint: .isDirectory)
    }
    if let app = apps.first(where: { $0.bundleID == target.bundleID }) {
      return app
    }
    let found = apps.map { "`\($0.lastPathComponent)` (\($0.bundleID ?? "no bundle id"))" }
    throw CrampetError(
      code: .buildFailed,
      message: "Scheme `\(target.scheme)` built, but no app with bundle id "
        + "`\(target.bundleID)`"
        + (found.isEmpty ? "" : ": it built \(found.joined(separator: ", "))"),
      hint: "Check `targets.ios.bundleId` in crampet.yaml.")
  }

  /// Clones `app` (a plain copy where the volume can't) into a folder of its own in `apps`: the
  /// next build rewrites, or with `force` deletes, the DerivedData it came from (D48). Call it
  /// holding the lock.
  func cloneApp(_ app: URL) throws -> URL {
    let copy = apps.appending(path: UUID().uuidString, directoryHint: .isDirectory)
      .appending(path: app.lastPathComponent, directoryHint: .isDirectory)
    do {
      try FileManager.default.createDirectory(
        at: copy.deletingLastPathComponent(), withIntermediateDirectories: true)
      if clonefile(app.path(percentEncoded: false), copy.path(percentEncoded: false), 0) != 0 {
        try FileManager.default.copyItem(at: app, to: copy)
      }
    } catch {
      throw CrampetError(
        code: .internal,
        message: "Can't copy `\(app.lastPathComponent)` for the caller: "
          + error.localizedDescription)
    }
    return copy
  }

  func deleteOldApps(olderThan maxAge: Duration) {
    for name in apps.entryNames {
      let copy = apps.appending(path: name, directoryHint: .isDirectory)
      if let made = copy.modificationDate,
        Duration.seconds(Date.now.timeIntervalSince(made)) > maxAge
      {
        try? FileManager.default.removeItem(at: copy)
      }
    }
  }
}

extension URL {
  /// Resolved, with no trailing slash, so every spelling of a folder is one string.
  fileprivate var canonicalPath: String {
    let path = standardizedFileURL.resolvingSymlinksInPath().path(percentEncoded: false)
    return path.count > 1 && path.hasSuffix("/") ? String(path.dropLast()) : path
  }

  fileprivate var bundleID: String? {
    let plist = try? PropertyListSerialization.propertyList(
      from: Data(contentsOf: appending(path: "Info.plist")), format: nil)
    return (plist as? [String: Any])?["CFBundleIdentifier"] as? String
  }
}
