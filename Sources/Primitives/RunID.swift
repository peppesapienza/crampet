import Foundation

/// One run: an execution of a selection of flows against one build on one device. A UUID's
/// string, so it encodes as a plain string.
public struct RunID: RawRepresentable, Hashable, Codable, Sendable, CustomStringConvertible {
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
