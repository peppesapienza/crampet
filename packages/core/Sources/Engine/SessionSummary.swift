import CrampetPrimitives
import Foundation

/// A session as a list shows it: what the index knows, without reading its log.
public struct SessionSummary: Sendable, Hashable, Identifiable {
  public enum Kind: String, Sendable, Hashable {
    case run
  }

  public let id: SessionID
  public let kind: Kind
  public let state: SessionState
  public let startedAt: Date
  /// `nil` while it runs.
  public let endedAt: Date?
  public let run: RunID?

  public init(
    id: SessionID, kind: Kind, state: SessionState, startedAt: Date, endedAt: Date?, run: RunID?
  ) {
    self.id = id
    self.kind = kind
    self.state = state
    self.startedAt = startedAt
    self.endedAt = endedAt
    self.run = run
  }
}
