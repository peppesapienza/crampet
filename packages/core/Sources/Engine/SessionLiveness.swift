import CrampetPersistence
import Foundation

/// Whether the writer of a session whose log has no terminal entry is still there (ADR-0016).
enum SessionLiveness: Sendable, Hashable {
  case live
  /// Its writer is gone; `lastWrite` is when its log was last written to.
  case abandoned(lastWrite: Date)

  /// How long a session without a lock may go without a write before it is called lost: those
  /// older than the lock, which can't be asked. A new session never needs it.
  static let quietLimit: TimeInterval = 3600

  /// - Parameters:
  ///   - lock: what probing the session's lock found.
  ///   - lastWrite: when the log was last written to; `nil` if it doesn't exist.
  init(lock: SessionLock.State, lastWrite: Date?, now: Date) {
    self =
      switch (lock, lastWrite) {
      case (.held, _): .live
      case (.free, let lastWrite): .abandoned(lastWrite: lastWrite ?? now)
      case (.unknown, let lastWrite?) where now.timeIntervalSince(lastWrite) > Self.quietLimit:
        .abandoned(lastWrite: lastWrite)
      case (.unknown, _): .live
      }
  }

  /// Reads the session's lock and its log's modification time.
  init(of folder: SessionFolder, at now: Date) {
    let attributes = try? FileManager.default.attributesOfItem(
      atPath: folder.events.path(percentEncoded: false))
    self.init(
      lock: SessionLock.probe(at: folder.lock),
      lastWrite: attributes?[.modificationDate] as? Date, now: now)
  }

  var lastWrite: Date? {
    if case .abandoned(let lastWrite) = self { lastWrite } else { nil }
  }
}
