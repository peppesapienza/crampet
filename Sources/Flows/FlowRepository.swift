import CrampetPrimitives

/// Where a project's flows are kept: its `.crampet/flows/**/*.flow.yaml` files, the source of
/// truth for flow content (docs/02-architecture.md §5). `Persistence` implements it.
public protocol FlowRepository: Sendable {
  /// Every flow, read and checked as a set.
  ///
  /// - Throws: `FLOW_INVALID` naming every problem (see `FlowLibrary.init(files:)`).
  func library() async throws -> FlowLibrary

  /// Writes `flow` in canonical form (`Flow.yaml`): to the file of the flow with its id, or for a
  /// new flow to the path its id implies (`FlowID.filePath`).
  ///
  /// - Throws: `FLOW_INVALID` when the flows wouldn't hold as a set with it (see
  ///   `FlowLibrary.saving(_:)`), or the others don't read.
  func save(_ flow: Flow) async throws
}

extension FlowRepository {
  /// Every flow, in id order.
  public func flows() async throws -> [Flow] {
    try await library().flows
  }

  /// The flow with this id.
  ///
  /// - Throws: `FLOW_INVALID` when there's none, or the flows don't read as a set.
  public func flow(_ id: FlowID) async throws -> Flow {
    try await library().flow(id)
  }
}
