import Foundation

/// One run: an execution of a selection of flows against one build on one device.
public struct RunID: RawRepresentable, Hashable, Codable, Sendable, CustomStringConvertible {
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
