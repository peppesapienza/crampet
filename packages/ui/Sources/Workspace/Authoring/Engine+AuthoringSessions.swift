import CrampetEngine
import CrampetPrimitives
import CrampetProjects

extension Engine: AuthoringSessions {
  public func startAuthoringSession(_ project: Project, _ request: AuthoringRequest) async throws
    -> SessionID
  {
    try await startAuthoring(project, request).session
  }
}
