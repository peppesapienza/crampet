import CrampetEngine
import CrampetPrimitives
import CrampetProjects

extension Engine: RunLauncher {
  public func launch(_ project: Project, _ request: RunRequest) async throws -> SessionID {
    try await startRun(project, request).session
  }
}
