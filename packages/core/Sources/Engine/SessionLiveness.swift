import CrampetPersistence
import Foundation

/// Whether the writer of a session whose log has no terminal entry is still there (ADR-0016).
enum SessionLiveness: Sendable, Hashable {
  case live
  /// Its writer is gone; `lastWrite` is when its log was last written to.
  case abandoned(lastWrite: Date)

  /// How long a session without a lock may go without a write before it is called lost. Only
  /// sessions older than the lock lack one; a new session never needs this.
  static let quietLimit: TimeInterval = 3600

  /// - Parameters:
  ///   - lock: what probing the session's lock found.
  ///   - lastWrite: when the log was last written to; `nil` if it doesn't exist.
  init(lock: SessionLock.State, lastWrite: Date?, now: Date) {
    self =
      switch (lock, lastWrite) {
      case (.held, _), (.unreadable, _): .live
      case (.free, let lastWrite): .abandoned(lastWrite: lastWrite ?? now)
      case (.unknown, let lastWrite?) where now.timeIntervalSince(lastWrite) > Self.quietLimit:
        .abandoned(lastWrite: lastWrite)
      case (.unknown, _): .live
      }
  }

  /// Probes the session's lock, and reads the log's modification time only when the lock leaves it
  /// open.
  init(of folder: SessionFolder, at now: Date = .now) {
    let lock = SessionLock.probe(at: folder.lock)
    let lastWrite =
      lock == .held || lock == .unreadable
      ? nil
      : (try? FileManager.default.attributesOfItem(
        atPath: folder.events.path(percentEncoded: false)))?[.modificationDate] as? Date
    self.init(lock: lock, lastWrite: lastWrite, now: now)
  }
}
