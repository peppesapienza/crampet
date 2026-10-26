import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Foundation

/// A checkout's flows, to browse and edit. `Engine` conforms; previews and tests pass fakes.
public protocol FlowCatalog: Sendable {
  /// - Throws: A `CrampetError`: `FLOW_INVALID` when the flows don't read as a set.
  func allFlows(_ project: Project) async throws -> [Flow]

  /// Where the flow files are, `.crampet/flows`; it may not exist yet.
  func flowsFolder(of project: Project) -> URL

  func lastResults(of project: Project) async throws -> [FlowID: RecordedResult]

  /// Reads `yaml` and checks that it holds with the other flows, without saving it.
  ///
  /// - Parameter id: The flow being edited, whose id the text can't change.
  /// - Throws: A `FLOW_INVALID` `CrampetError` locating the problem.
  func checkFlow(yaml: String, replacing id: FlowID?, in project: Project) async throws -> Flow

  /// Saves `yaml` in canonical form, as `checkFlow` checks it.
  func saveFlow(yaml: String, replacing id: FlowID?, in project: Project) async throws -> Flow
}
