/// A Claude model for `--model`: an alias Claude Code resolves (`sonnet`) or a full id
/// (`claude-sonnet-5-5`). Open-ended: any alias or id Claude Code accepts.
///
/// Claude Code resolves an alias to the latest model of that family for the account it runs
/// under, and reports the id it chose in `system/init` (`ClaudeCodeEvent.Session.model`). Crampet's
/// defaults are aliases, so a new model needs a Claude Code update, not a Crampet release; a project
/// pins a full id in `crampet.yaml` when it wants a fixed model.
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

  /// The latest Sonnet.
  public static let sonnet = Self(rawValue: "sonnet")
  /// The latest Haiku.
  public static let haiku = Self(rawValue: "haiku")
  /// The latest Opus.
  public static let opus = Self(rawValue: "opus")
}
