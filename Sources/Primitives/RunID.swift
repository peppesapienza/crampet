import Foundation

/// One run: an execution of a selection of flows against one build on one device.
/// Always a UUID, so it's safe as a folder name; encodes as its string.
public struct RunID: RawRepresentable, Hashable, Codable, Sendable, CustomStringConvertible {
  public let rawValue: UUID

  public init(rawValue: UUID) {
    self.rawValue = rawValue
  }

  /// A new, random id.
  public init() {
    self.init(rawValue: UUID())
  }

  /// The standard library encodes a `RawRepresentable` as its raw value only for primitive raw
  /// values; a UUID raw value would encode as `{"rawValue": …}`.
  public init(from decoder: any Decoder) throws {
    self.init(rawValue: try UUID(from: decoder))
  }

  public func encode(to encoder: any Encoder) throws {
    try rawValue.encode(to: encoder)
  }

  public var description: String { rawValue.uuidString }
}
