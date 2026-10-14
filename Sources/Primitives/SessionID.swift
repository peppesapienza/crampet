import Foundation

/// A long-running, event-logged use case (authoring, run, heal); names its folder under
/// `sessions/` (docs/02-architecture.md §5). A UUID's string, so it encodes as a plain string.
public struct SessionID: RawRepresentable, Hashable, Codable, Sendable, CustomStringConvertible {
  public let rawValue: String

  public init(rawValue: String) {
    self.rawValue = rawValue
  }

  /// A new, random id.
  public init() {
    self.init(rawValue: UUID().uuidString)
  }

  public var description: String { rawValue }
}
