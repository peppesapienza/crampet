import CrampetEngine
import CrampetPrimitives
import Foundation
import Observation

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
    do {
      try await sessions.follow(id, from: state.lastSeq + 1) { entries in
        var next = state
        for entry in entries { next.apply(entry) }
        state = next
      }
    } catch is CancellationError {
    } catch {
      failure = CrampetError(wrapping: error)
    }
  }
}
