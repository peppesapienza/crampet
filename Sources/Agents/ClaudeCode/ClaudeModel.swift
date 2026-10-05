/// A Claude model id for `--model`, e.g. `claude-sonnet-5-5`. Open-ended: any id or alias Claude
/// Code accepts.
public struct ClaudeModel: RawRepresentable, Hashable, Sendable, ExpressibleByStringLiteral,
  CustomStringConvertible
{
  public let rawValue: String

  public init(rawValue: String) {
    self.rawValue = rawValue
  }

  public init(stringLiteral value: String) {
    self.init(rawValue: value)
  }

  public var description: String { rawValue }
}
