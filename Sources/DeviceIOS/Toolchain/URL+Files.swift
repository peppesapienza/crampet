import CrampetPrimitives
import CryptoKit
import Foundation

extension URL {
  /// SHA-256 over each path, relative to this folder, and that file's bytes, in path order: the
  /// files a build reads or makes, as one value (`DriverBuild`'s key, an app's fingerprint).
  func contentHash(of relativePaths: [String]) throws -> String {
    var hasher = SHA256()
    for path in relativePaths.sorted() {
      hasher.update(data: Data("\(path)\0".utf8))
      hasher.update(data: try Data(contentsOf: appending(path: path), options: .mappedIfSafe))
      hasher.update(data: Data([0]))
    }
    return hasher.finalize().hex
  }

  /// When this file was last modified.
  var modificationDate: Date? {
    try? resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
  }

  /// The names of what this folder holds; empty when it can't be read.
  var entryNames: [String] {
    (try? FileManager.default.contentsOfDirectory(atPath: path(percentEncoded: false))) ?? []
  }

  /// Runs `body` holding an exclusive `flock(2)` on this file, created if needed, and waits while
  /// another process (the app, the CLI) or task holds it. The kernel drops the lock if the
  /// process dies, so a crash never leaves it held.
  ///
  /// The wait polls, so a cancelled task stops waiting: a blocking `flock` would hold a
  /// cooperative thread.
  ///
  /// `body` may remove the file (pruning does). A lock taken on a file that has since been
  /// removed or replaced is dropped and taken again on the one that's there, so two holders
  /// never share a lock by sharing a file that no longer has a name.
  ///
  /// - Throws: `CancellationError` when cancelled while waiting; `INTERNAL` when the file can't
  ///   be created or locked; what `body` throws.
  func withExclusiveLock<T>(
    isolation: isolated (any Actor)? = #isolation, _ body: () async throws -> T
  ) async throws -> T {
    try await withExclusiveLock(waiting: true, isolation: isolation, body)!
  }

  /// Like `withExclusiveLock`, but gives up, returning `nil` without running `body`, when
  /// someone holds the lock.
  func withExclusiveLockIfFree<T>(
    isolation: isolated (any Actor)? = #isolation, _ body: () async throws -> T
  ) async throws -> T? {
    try await withExclusiveLock(waiting: false, isolation: isolation, body)
  }

  private func withExclusiveLock<T>(
    waiting: Bool, isolation: isolated (any Actor)?, _ body: () async throws -> T
  ) async throws -> T? {
    let path = path(percentEncoded: false)
    try FileManager.default.createDirectory(
      at: deletingLastPathComponent(), withIntermediateDirectories: true)
    while true {
      let descriptor = open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0o644)
      guard descriptor >= 0 else {
        throw CrampetError(code: .internal, message: "Can't open the lock `\(path)`: \(errorText)")
      }
      defer { close(descriptor) }
      guard flock(descriptor, LOCK_EX | LOCK_NB) == 0 else {
        guard errno == EWOULDBLOCK else {
          throw CrampetError(code: .internal, message: "Can't lock `\(path)`: \(errorText)")
        }
        guard waiting else { return nil }
        try await Task.sleep(for: .milliseconds(50))
        continue
      }
      defer { flock(descriptor, LOCK_UN) }
      if isFile(descriptor) {
        return try await body()
      }
    }
  }

  /// Whether this path still names the file `descriptor` is open on.
  private func isFile(_ descriptor: Int32) -> Bool {
    var opened = stat()
    var named = stat()
    return fstat(descriptor, &opened) == 0 && stat(path(percentEncoded: false), &named) == 0
      && opened.st_ino == named.st_ino && opened.st_dev == named.st_dev
  }

  private var errorText: String { String(cString: strerror(errno)) }
}

extension Digest {
  /// Lowercase hex, as `shasum` prints a digest.
  var hex: String { map { String(format: "%02x", $0) }.joined() }
}
