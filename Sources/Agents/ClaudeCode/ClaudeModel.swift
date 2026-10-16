/// A Claude model for `--model`: an alias Claude Code resolves (`sonnet`) or a full id
/// (`claude-sonnet-5-5`); any alias or id Claude Code accepts.
///
/// An alias resolves to the latest model of that family for the account (the chosen id is in
/// `system/init`). Crampet's defaults are aliases, so a new model needs a Claude Code update, not
/// a Crampet release; a project pins a full id in `crampet.yaml` for a fixed model.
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

  public static let sonnet = Self(rawValue: "sonnet")
  public static let haiku = Self(rawValue: "haiku")
  public static let opus = Self(rawValue: "opus")
}
