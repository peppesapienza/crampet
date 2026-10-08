/// A flow's stable identity, e.g. `auth.login`: dot-separated segments of letters, digits, `-`
/// and `_`. Used by `runFlow`, run history and heal proposals; a flow's file name isn't its
/// identity (docs/04-flow-format.md).
public struct FlowID: RawRepresentable, Hashable, Comparable, Codable, Sendable,
  ExpressibleByStringLiteral, CustomStringConvertible
{
  public let rawValue: String

  public init(rawValue: String) {
    self.rawValue = rawValue
  }

  public init(stringLiteral value: String) {
    self.init(rawValue: value)
  }

  public var description: String { rawValue }

  /// Whether the id has the form flows require: non-empty segments of letters, digits, `-` and
  /// `_`, separated by single dots.
  public var isWellFormed: Bool {
    rawValue.split(separator: ".", omittingEmptySubsequences: false).allSatisfy(\.isIDSegment)
  }

  public static func < (lhs: Self, rhs: Self) -> Bool { lhs.rawValue < rhs.rawValue }
}

extension StringProtocol {
  /// Whether it's one segment of a `FlowID` (or a step id): non-empty ASCII letters, digits, `-`
  /// and `_`.
  public var isIDSegment: Bool {
    !isEmpty && allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-" || $0 == "_") }
  }
}
