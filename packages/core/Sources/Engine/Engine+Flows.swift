import CrampetExecution
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation

// Browsing and editing a project's flows, for the app's Flows screen (#42). Like the use cases in
// `Engine+Projects`, they read the flow files afresh: the files are the source of truth.

extension Engine {
  /// The project's flows with their steps, in id order, read afresh from its files.
  ///
  /// - Throws: As `flows(_:)`.
  @concurrent
  public nonisolated func allFlows(_ project: Project) async throws -> [Flow] {
    try await library(of: project).flows
  }

  /// The folder the project's flow files are in, `.crampet/flows`, for the app to reveal. It may
  /// not exist yet: saving the first flow creates it.
  public nonisolated func flowsFolder(of project: Project) -> URL {
    project.folder.flows.directory
  }

  /// Reads a flow file's text, as an editor holds it, and checks that it would hold with the
  /// project's other flows, without writing it.
  ///
  /// - Parameter id: The flow being edited. Its id is its identity, so the text can't change it:
  ///   that would save another flow beside it.
  /// - Throws: `FLOW_INVALID` locating the first problem by line and column; also when the text
  ///   has another id than `id`, calls a flow no one has, or would share a file with another flow.
  @concurrent
  public nonisolated func checkFlow(
    yaml: String, replacing id: FlowID? = nil, in project: Project
  ) async throws -> Flow {
    let flow = try Flow(edited: yaml, replacing: id)
    _ = try await library(of: project).saving(flow)
    return flow
  }

  /// Checks a flow's text as `checkFlow(yaml:replacing:in:)` does and writes it in canonical form,
  /// to the file of the flow with its id or, for a new flow, to the path its id implies. The
  /// canonical form keeps no comments (O4).
  ///
  /// - Returns: The flow as saved.
  /// - Throws: As `checkFlow(yaml:replacing:in:)`; `INTERNAL` naming a file that couldn't be written.
  @concurrent
  public nonisolated func saveFlow(
    yaml: String, replacing id: FlowID? = nil, in project: Project
  ) async throws -> Flow {
    let flow = try Flow(edited: yaml, replacing: id)
    try project.folder.checkExists()
    // Checks that it holds with the other flows, as `checkFlow` does.
    try await project.folder.flows.save(flow)
    return flow
  }

  /// Each flow's latest recorded result in the project's run history, by flow id; flows that never
  /// ran have none.
  ///
  /// - Throws: `STORAGE_FAILED` when the index can't be read.
  public func lastResults(of project: Project) async throws -> [FlowID: RecordedResult] {
    try await SQLiteRunRepository(store: index()).latestResults(in: project.id)
  }
}

extension Flow {
  /// A flow read from the text under edit.
  ///
  /// - Throws: `FLOW_INVALID` when it doesn't read or its id isn't `id`: a flow's id is its
  ///   identity, so editing it would save another flow beside this one.
  fileprivate init(edited yaml: String, replacing id: FlowID?) throws {
    try self.init(yaml: yaml)
    if let id, self.id != id {
      throw CrampetError(
        code: .flowInvalid, message: "The id is `\(self.id)`, and this flow's is `\(id)`",
        hint: "A flow's id is its identity: keep it, or save a new flow")
    }
  }
}
