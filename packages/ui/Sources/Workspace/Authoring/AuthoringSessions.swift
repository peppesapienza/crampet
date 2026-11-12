import CrampetEngine
import CrampetPrimitives
import CrampetProjects

/// What the Author screen needs from Engine's authoring sessions. The engine conforms
/// (`Engine+AuthoringSessions.swift`); previews and tests pass fakes.
public protocol AuthoringSessions: Sendable {
  /// Starts authoring and returns its session once its start is logged: its progress, and what it
  /// waits for, are the session's events.
  func startAuthoringSession(_ project: Project, _ request: AuthoringRequest) async throws
    -> SessionID

  /// The human's answer to what the session waits for; it throws for one its state doesn't take.
  func reply(_ session: SessionID, _ reply: AuthoringReply) async throws

  /// Returns once the session has ended `cancelled`.
  func cancel(_ session: SessionID) async
}
