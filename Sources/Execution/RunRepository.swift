import CrampetFlows
import CrampetPrimitives
import Foundation

/// Run history: runs, the results of their flows and the flow versions that ran (D23).
/// Implemented by Persistence over `crampet.sqlite`, an index that can be rebuilt from the
/// sessions' event logs (D37); a shared store could implement it later without touching callers.
/// Only Engine writes to it.
public protocol RunRepository: Sendable {
  /// Records a run as it starts. Its project must have been recorded.
  func insert(_ run: Run) async throws

  /// Records one flow's result, after the run's earlier ones.
  ///
  /// - Parameter flows: the canonical text (`Flow.yaml`) of every flow that ran
  ///   (`result.flowsThatRan`). Each distinct text is stored once, and its snapshot is the
  ///   version the result points to.
  /// - Throws: `INVALID_ARGS` when the run isn't running or a flow that ran has no text.
  @discardableResult
  func append(_ result: RunResult, flows: [FlowID: String], finishedAt: Date, to run: RunID)
    async throws -> RecordedResult

  /// Records how a running run ended. Throws `INVALID_ARGS` when it isn't running or `status`
  /// is `running`.
  func finish(_ run: RunID, status: Run.Status, at date: Date) async throws

  func run(_ id: RunID) async throws -> Run?

  /// A run's results, in the order its flows ran.
  func results(in run: RunID) async throws -> [RecordedResult]

  /// A project's runs, newest first.
  func runs(in project: ProjectID, limit: Int) async throws -> [Run]

  /// A flow's results in a project, newest first; with `status`, only those. The last green
  /// result is `history(of:in:status: .passed, limit: 1)`.
  func history(of flow: FlowID, in project: ProjectID, status: RunResult.Status?, limit: Int)
    async throws -> [RecordedResult]

  /// The canonical text of a flow version.
  func flowText(_ snapshot: FlowSnapshotID) async throws -> String?
}
