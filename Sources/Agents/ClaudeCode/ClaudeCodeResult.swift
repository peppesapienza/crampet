import Foundation

/// The `result` line: outcome, cost and usage of the whole turn.
public struct ClaudeCodeResult: Hashable, Sendable {
  public struct Usage: Hashable, Sendable {
    public let inputTokens: Int
    public let outputTokens: Int
    public let cacheCreationInputTokens: Int
    public let cacheReadInputTokens: Int
  }

  /// How the turn ended. Open-ended: a newer Claude Code may report others.
  public struct Subtype: RawRepresentable, Hashable, Sendable, CustomStringConvertible {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public var description: String { rawValue }

    public static let success = Self(rawValue: "success")
    public static let errorMaxTurns = Self(rawValue: "error_max_turns")
    public static let errorMaxBudgetUSD = Self(rawValue: "error_max_budget_usd")
    public static let errorDuringExecution = Self(rawValue: "error_during_execution")
  }

  /// Why the turn stopped. Open-ended: a newer Claude Code may report others.
  public struct TerminalReason: RawRepresentable, Hashable, Sendable, CustomStringConvertible {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public var description: String { rawValue }

    public static let completed = Self(rawValue: "completed")
    public static let apiError = Self(rawValue: "api_error")
  }

  public let sessionID: String
  public let subtype: Subtype?
  public let isError: Bool
  /// The final answer's text, or the error message.
  public let text: String?
  /// The JSON answer when the turn had an output schema.
  public let structuredOutput: Data?
  public let costUSD: Double
  public let turns: Int
  public let duration: Duration
  public let usage: Usage
  /// Why the turn stopped, when Claude Code says.
  public let terminalReason: TerminalReason?
  /// Tool calls Claude Code refused, e.g. a built-in tool the role isn't allowed.
  public let permissionDenials: Int

}
