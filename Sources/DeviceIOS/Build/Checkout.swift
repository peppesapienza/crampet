import CrampetPrimitives
import CrampetProjects
import CryptoKit
import Foundation

/// Where one checkout of a project builds: its DerivedData, lock, root record and log, named after
/// a hash of its root's path, so two worktrees of a project never share a build database.
struct Checkout: Sendable {
  /// The project's folder in the builds root, which holds the checkout's files.
  let folder: URL
  /// A hash of the root's path, 16 hex digits: what the checkout's files are named after.
  let name: String

  init(root: URL, folder: URL) {
    let path = Self.resolvedPath(of: root)
    self.init(
      name: String(SHA256.hash(data: Data(path.utf8)).hex.prefix(Self.nameLength)), folder: folder)
  }

  init(name: String, folder: URL) {
    self.folder = folder
    self.name = name
  }

  var derivedData: URL { folder.appending(path: name, directoryHint: .isDirectory) }
  var lock: URL { folder.appending(path: "\(name)\(Self.lockSuffix)") }
  /// The checkout's root and, by when it was last written, when the checkout was last built.
  var rootRecord: URL { folder.appending(path: "\(name)\(Self.rootSuffix)") }
  var failedLog: URL { folder.appending(path: "\(name)\(Self.failedLogSuffix)") }

  private static func resolvedPath(of root: URL) -> String {
    root.standardizedFileURL.resolvingSymlinksInPath().path(percentEncoded: false)
  }

  /// The prefix of a DerivedData moved aside to be deleted: `<checkout>.discarded-<uuid>`.
  static let discardedInfix = ".discarded-"
  private var discardedPrefix: String { "\(name)\(Self.discardedInfix)" }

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

  static let nameLength = 16
  static let lockSuffix = ".lock"
  static let rootSuffix = ".root"
  static let failedLogSuffix = ".failed.log"

  /// Notes that the checkout is being built now, for `prune` to read. Call it holding the lock.
  /// Best effort: without the record, the checkout is pruned only by age.
  func recordBuild(of root: URL) {
    try? Data(Self.resolvedPath(of: root).utf8).write(to: rootRecord)
  }

  /// The app `target` built: the one in the configuration's products with the target's bundle id.
  func app(_ target: ProjectConfig.IOSTarget) throws -> URL {
    let products = derivedData.appending(
      path: "Build/Products/\(target.configuration)-iphonesimulator", directoryHint: .isDirectory)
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
}

extension URL {
  /// An app's `CFBundleIdentifier`.
  fileprivate var bundleID: String? {
    let plist = try? PropertyListSerialization.propertyList(
      from: Data(contentsOf: appending(path: "Info.plist")), format: nil)
    return (plist as? [String: Any])?["CFBundleIdentifier"] as? String
  }
}
