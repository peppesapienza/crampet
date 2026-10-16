import CryptoKit
import Foundation

extension URL {
  /// SHA-256 over each path, relative to this folder, and that file's bytes, in path order: the
  /// files a build reads or makes, as one value (`DriverBuild`'s key, an app's fingerprint).
  func contentHash(of relativePaths: [String]) throws -> SHA256.Digest {
    var hasher = SHA256()
    for path in relativePaths.sorted() {
      hasher.update(data: Data("\(path)\0".utf8))
      hasher.update(data: try Data(contentsOf: appending(path: path), options: .mappedIfSafe))
      hasher.update(data: Data([0]))
    }
    return hasher.finalize()
  }

  /// When this file was last modified.
  var modificationDate: Date? {
    try? resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
  }

  /// The names of what this folder holds; empty when it can't be read.
  var entryNames: [String] {
    (try? FileManager.default.contentsOfDirectory(atPath: path(percentEncoded: false))) ?? []
  }
}
