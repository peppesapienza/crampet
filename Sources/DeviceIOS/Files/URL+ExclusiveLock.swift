import CrampetPrimitives
import Foundation

extension URL {
  /// Runs `body` holding an exclusive `flock(2)` on this file, created if needed, waiting while
  /// another process (the app, the CLI) or task holds it. The kernel drops the lock if the process
  /// dies, so a crash never leaves it held. The wait polls, so a cancelled task stops waiting (a
  /// blocking `flock` would hold a cooperative thread).
  ///
  /// `body` may remove the file: a lock taken on a file since removed or replaced is dropped and
  /// retaken on the one that's there, so two holders never share a lock on a nameless file.
  ///
  /// - Throws: `CancellationError` when cancelled while waiting; `INTERNAL` when the file or its
  /// folder can't be created or locked; what `body` throws.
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
    do {
      try FileManager.default.createDirectory(
        at: deletingLastPathComponent(), withIntermediateDirectories: true)
    } catch {
      throw CrampetError(
        code: .internal,
        message: "Can't create the folder of the lock `\(path)`: \(error.localizedDescription)")
    }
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
