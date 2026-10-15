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

  /// Runs `body` holding an exclusive `flock(2)` on this file, created if needed, and waits while
  /// another process (the app, the CLI) or task holds it. The kernel drops the lock if the
  /// process dies, so a crash never leaves it held.
  ///
  /// The wait polls, so a cancelled task stops waiting: a blocking `flock` would hold a
  /// cooperative thread.
  ///
  /// - Throws: `CancellationError` when cancelled while waiting; `INTERNAL` when the file can't
  ///   be created or locked; what `body` throws.
  func withExclusiveLock<T>(
    isolation: isolated (any Actor)? = #isolation, _ body: () async throws -> T
  ) async throws -> T {
    let path = path(percentEncoded: false)
    try FileManager.default.createDirectory(
      at: deletingLastPathComponent(), withIntermediateDirectories: true)
    let descriptor = open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0o644)
    guard descriptor >= 0 else {
      throw CrampetError(code: .internal, message: "Can't open the lock `\(path)`: \(errorText)")
    }
    defer { close(descriptor) }
    while flock(descriptor, LOCK_EX | LOCK_NB) != 0 {
      guard errno == EWOULDBLOCK else {
        throw CrampetError(code: .internal, message: "Can't lock `\(path)`: \(errorText)")
      }
      try await Task.sleep(for: .milliseconds(50))
    }
    defer { flock(descriptor, LOCK_UN) }
    return try await body()
  }

  private var errorText: String { String(cString: strerror(errno)) }
}

extension Digest {
  /// Lowercase hex, as `shasum` prints a digest.
  var hex: String { map { String(format: "%02x", $0) }.joined() }
}
