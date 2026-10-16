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
/// <checkout>.discarded-<uuid>/   a DerivedData `force` moved aside, deleted while the next
///                                build runs
/// ```
struct Checkout: Sendable {
  static let nameLength = SHA256.Digest.shortHexLength
  static let lockSuffix = ".lock"
  static let rootSuffix = ".root"
  static let failedLogSuffix = ".failed.log"
  static let discardedInfix = ".discarded-"

  /// The project's folder in the builds root, which holds the checkout's files.
  let folder: URL
  /// A hash of the root's path, 16 hex digits: what the checkout's files are named after.
  let name: String
  /// The root's resolved path, for `recordBuild`; `nil` for a checkout found by its files.
  private let rootPath: String?

  init(root: URL, folder: URL) {
    let path = root.standardizedFileURL.resolvingSymlinksInPath().path(percentEncoded: false)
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
      rest.isEmpty || [Self.lockSuffix, Self.rootSuffix, Self.failedLogSuffix].contains(rest)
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
  /// What the names of the DerivedData this checkout moved aside start with.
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
