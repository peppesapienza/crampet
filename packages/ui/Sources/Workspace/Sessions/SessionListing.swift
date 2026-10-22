import CrampetEngine
import CrampetProjects

/// What the app needs from `Engine.sessions(of:limit:)`.
public protocol SessionListing: Sendable {
  /// The project's sessions, newest first.
  func sessions(of project: Project, limit: Int) async throws -> [SessionSummary]
}
