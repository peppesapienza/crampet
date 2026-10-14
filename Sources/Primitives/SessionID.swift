import Foundation

/// A long-running, event-logged use case (authoring, run, heal); names its folder under
/// `sessions/` (docs/02-architecture.md §5).
public struct SessionID: RawRepresentable, Hashable, Codable, Sendable, CustomStringConvertible {
  public let rawValue: UUID

  public init(rawValue: UUID) {
    self.rawValue = rawValue
  }

  /// A new, random id.
  public init() {
    self.init(rawValue: UUID())
  }

  public var description: String { rawValue.uuidString }
}
