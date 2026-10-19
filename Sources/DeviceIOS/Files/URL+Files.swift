import CrampetPrimitives
import CryptoKit
import Foundation

extension URL {
  /// SHA-256 over each path, relative to this folder, and that file's bytes, in path order: the
  /// files a build reads or makes, as one value (`DriverBuild`'s key, an app's fingerprint).
  ///
  /// - Throws: `BUILD_FAILED` when a file can't be read.
  func contentHash(of relativePaths: [String]) throws -> SHA256.Digest {
    var hasher = SHA256()
    for file in relativePaths.sorted() {
      hasher.update(data: Data("\(file)\0".utf8))
      do {
        hasher.update(data: try Data(contentsOf: appending(path: file), options: .mappedIfSafe))
      } catch {
        throw CrampetError(
          code: .buildFailed,
          message: "Can't read `\(file)` in `\(path(percentEncoded: false))`: "
            + error.localizedDescription)
      }
      hasher.update(data: Data([0]))
    }
    return hasher.finalize()
  }

  var modificationDate: Date? {
    try? resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
  }

  var exists: Bool { FileManager.default.fileExists(atPath: path(percentEncoded: false)) }

  var isFolder: Bool {
    var isDirectory: ObjCBool = false
    return FileManager.default.fileExists(
      atPath: path(percentEncoded: false), isDirectory: &isDirectory)
      && isDirectory.boolValue
  }

  /// The names of what this folder holds; empty when it can't be read.
  var entryNames: [String] {
    (try? FileManager.default.contentsOfDirectory(atPath: path(percentEncoded: false))) ?? []
  }

  /// The first `.xctestrun` in this folder by name.
  var xctestrunFile: URL? {
    entryNames.filter { $0.hasSuffix(".xctestrun") }.sorted().first.map { appending(path: $0) }
  }

  /// This property list file's top-level dictionary; `nil` when it can't be read as one.
  var propertyList: [String: Any]? {
    (try? Data(contentsOf: self)).flatMap {
      try? PropertyListSerialization.propertyList(from: $0, format: nil) as? [String: Any]
    }
  }
}
