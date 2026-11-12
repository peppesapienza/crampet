import CrampetEngine
import CrampetPrimitives
import Synchronization

extension SessionEvents {
  /// Reads `session`'s entries from number `seq` until it ends, the stream fails or the caller is
  /// cancelled, and hands them to `apply` a batch per main-actor turn.
  ///
  /// A past session's log arrives at once: applied an entry per turn, a view would draw every
  /// step appearing. A child reads ahead, and each turn applies all it has read.
  @MainActor
  func follow(
    _ session: SessionID, from seq: Int, apply: @MainActor ([SessionEntry]) -> Void
  ) async throws {
    let entries = await events(session, from: seq)
    let pending = Pending()
    let (wakes, wake) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1))
    try await withThrowingTaskGroup { group in
      group.addTask {
        defer { wake.finish() }
        for try await entry in entries {
          pending.append(entry)
          wake.yield()
        }
      }
      for await _ in wakes { apply(pending.take()) }
      try await group.waitForAll()
    }
  }
}

/// The entries the reader has read and `follow` hasn't applied yet.
private final class Pending: Sendable {
  private let entries = Mutex<[SessionEntry]>([])

  func append(_ entry: SessionEntry) {
    entries.withLock { $0.append(entry) }
  }

  func take() -> [SessionEntry] {
    entries.withLock { entries in
      defer { entries = [] }
      return entries
    }
  }
}
