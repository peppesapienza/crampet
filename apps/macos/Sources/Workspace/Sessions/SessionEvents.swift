import CrampetEngine
import CrampetPersistence
import CrampetPrimitives

/// What the app needs from `Engine.events`: a session's event log, then its live events. The
/// engine conforms (`Engine+SessionEvents.swift`); previews and tests use `SessionReplay`.
public protocol SessionEvents: Sendable {
  /// The entries of `session` from number `seq` (counting from 1), until the one that ends it.
  func events(_ session: SessionID, from seq: Int) async
    -> AsyncThrowingStream<SessionEntry, any Error>
}

extension SessionEvents {
  public func events(_ session: SessionID) async -> AsyncThrowingStream<SessionEntry, any Error> {
    await events(session, from: 1)
  }
}
