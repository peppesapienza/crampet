import CrampetEngine
import CrampetPrimitives
import Foundation
import Observation
import Synchronization

/// A run session as the Runs screen shows it: follows `SessionEvents` and folds each entry into
/// `state`. A view calls `follow` from its `.task`, so leaving the screen cancels the
/// subscription while the session goes on in Engine.
@MainActor @Observable
public final class RunModel {
  public private(set) var state = RunViewState()
  /// Why following stopped, if it did not end with the session or a cancellation.
  public private(set) var failure: CrampetError?

  @ObservationIgnored private let sessions: any SessionEvents
  @ObservationIgnored private var session: SessionID?

  public init(sessions: some SessionEvents) {
    self.sessions = sessions
  }

  /// Applies the entries of `id` until the session ends, the stream fails or the caller is
  /// cancelled. Following the same session again resumes after the last entry applied; another
  /// session starts from an empty state.
  public func follow(_ id: SessionID) async {
    if session != id {
      session = id
      state = RunViewState()
    }
    failure = nil
    let entries = await sessions.events(id, from: state.lastSeq + 1)
    // A past session's log arrives at once: applied an entry per main-actor turn, the view drew
    // every step appearing. A child reads ahead, and each turn here applies all it has read.
    let pending = Pending()
    let (wakes, wake) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1))
    do {
      try await withThrowingTaskGroup { group in
        group.addTask {
          defer { wake.finish() }
          for try await entry in entries {
            pending.append(entry)
            wake.yield()
          }
        }
        for await _ in wakes {
          var next = state
          for entry in pending.take() { next.apply(entry) }
          state = next
        }
        try await group.waitForAll()
      }
    } catch is CancellationError {
    } catch {
      failure = CrampetError(wrapping: error)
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
