import CrampetPrimitives
import Foundation

/// The lock a session's writer holds while it can write the log (ADR-0016): an exclusive `flock`
/// that the kernel drops when the process dies. The descriptor is `O_CLOEXEC`, so the processes
/// the session starts don't inherit it.
public final class SessionLock {
  public enum State: Sendable, Hashable {
    /// A writer holds it: the session is alive.
    case held
    /// Nobody does, and a writer takes it before the first line of the log: it is gone.
    case free
    /// There's no lock to ask: a session older than the lock, a copied folder, or a file system
    /// without locks.
    case unknown
    /// There is one but this process can't open it (no descriptors left, not its file), so it
    /// can't say whether a writer is there.
    case unreadable
  }

  private var descriptor: Int32?

  /// Creates the lock file, and its folder if needed, and takes the lock. A file system without
  /// locks leaves the session unlocked, which readers see as `unknown`, rather than stopping it.
  ///
  /// - Throws: `STORAGE_FAILED` when the file can't be created, or another process already holds it.
  public init(at url: URL) throws {
    let path = url.path(percentEncoded: false)
    do {
      try FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    } catch {
      throw Self.failure("create the folder of", path, error.localizedDescription)
    }
    let descriptor = open(path, O_RDWR | O_CREAT | O_CLOEXEC, 0o644)
    guard descriptor >= 0 else { throw Self.failure("open", path, Self.reason) }
    guard flock(descriptor, LOCK_EX | LOCK_NB) == 0 else {
      let isHeld = errno == EWOULDBLOCK
      let reason = Self.reason
      close(descriptor)
      if isHeld { throw Self.failure("lock", path, "another process holds it") }
      // `probe` gets the same error, so readers don't take the session for locked.
      return
    }
    self.descriptor = descriptor
  }

  /// Lets go of the lock; dropping the lock does too. Does nothing once it has.
  public func release() {
    guard let descriptor else { return }
    self.descriptor = nil
    close(descriptor)
  }

  deinit {
    release()
  }

  /// Whether a writer holds the lock at `url`.
  public static func probe(at url: URL) -> State {
    let descriptor = open(url.path(percentEncoded: false), O_RDONLY | O_CLOEXEC)
    guard descriptor >= 0 else { return errno == ENOENT ? .unknown : .unreadable }
    defer { close(descriptor) }
    if flock(descriptor, LOCK_SH | LOCK_NB) == 0 {
      flock(descriptor, LOCK_UN)
      return .free
    }
    return errno == EWOULDBLOCK ? .held : .unknown
  }

  private static var reason: String { String(cString: strerror(errno)) }

  private static func failure(_ action: String, _ path: String, _ reason: String) -> CrampetError {
    CrampetError(
      code: .storageFailed, message: "Couldn't \(action) the session lock \(path): \(reason)")
  }
}

extension SessionFolder {
  /// The lock its writer holds while the session can write its log (`SessionLock`).
  public var lock: URL { url.appending(path: "session.lock") }
}
