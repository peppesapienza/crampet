import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation

/// A session as a list shows it: what the index knows, without reading its log.
public struct SessionSummary: Sendable, Hashable, Identifiable {
  public enum Kind: String, Sendable, Hashable {
    case run
  }

  public let id: SessionID
  public let kind: Kind
  /// `abandoned` when the index says it runs but its process is gone (ADR-0016).
  public let state: SessionState
  public let startedAt: Date
  /// `nil` while it runs; for an `abandoned` session, when its log was last written to.
  public let endedAt: Date?
  public let run: RunID?
  /// The verdicts of the flows that have finished, in the order they ran.
  public let flows: [Flow]

  public struct Flow: Sendable, Hashable {
    public let id: FlowID
    public let status: RunResult.Status

    public init(id: FlowID, status: RunResult.Status) {
      self.id = id
      self.status = status
    }
  }

  public init(
    id: SessionID, kind: Kind, state: SessionState, startedAt: Date, endedAt: Date?, run: RunID?,
    flows: [Flow] = []
  ) {
    self.id = id
    self.kind = kind
    self.state = state
    self.startedAt = startedAt
    self.endedAt = endedAt
    self.run = run
    self.flows = flows
  }
}
