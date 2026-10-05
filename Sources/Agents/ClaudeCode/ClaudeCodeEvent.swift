/// One line of `claude --output-format stream-json`, reduced to what Crampet uses. Decoded with
/// `init(line:)`.
///
/// Decoding is tolerant: unknown message types, unknown fields and lines that aren't JSON (Claude
/// Code prints a few warnings on stdout) become `.other`, so a newer CLI doesn't break a turn.
public enum ClaudeCodeEvent: Hashable, Sendable {
  /// `system/init`: the session is set up; the MCP servers' status is known.
  case started(Session)
  /// An assistant message: text, tool calls, thinking.
  case assistant([Content])
  /// Tool results fed back to the model (a `user` message).
  case toolResults([ToolResult])
  /// `system/api_retry`: the API call failed and Claude Code is retrying.
  case retrying(attempt: Int?, error: String?)
  /// `result`: the turn is over.
  case finished(ClaudeCodeResult)
  /// Anything else, as `type` or `type/subtype` (or the raw line if it isn't JSON).
  case other(String)
}

extension ClaudeCodeEvent {
  /// A block of an assistant message.
  public enum Content: Hashable, Sendable {
    case text(String)
    case thinking(String)
    /// A tool call with its arguments.
    case toolUse(id: String, name: String, input: JSONValue)
  }

  /// A tool's answer to a `toolUse`.
  public struct ToolResult: Hashable, Sendable {
    public let toolUseID: String
    public let isError: Bool
    /// The result's text blocks, joined.
    public let text: String
  }
}
