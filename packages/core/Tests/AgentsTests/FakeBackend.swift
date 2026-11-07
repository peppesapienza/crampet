import Foundation
import Synchronization

@testable import CrampetAgents

/// A backend that answers every turn the same way and records the turns.
final class FakeBackend: AgentBackend {
  private let outcome: Result<ClaudeCodeResult, any Error>
  private let recorded = Mutex<[ClaudeCodeCLI.Turn]>([])

  init(result: ClaudeCodeResult) { outcome = .success(result) }
  init(error: any Error) { outcome = .failure(error) }

  /// A backend whose turn ends with `answer` as its structured output.
  static func answering(_ answer: String) -> FakeBackend {
    FakeBackend(result: .make(structuredOutput: Data(answer.utf8)))
  }

  var turns: [ClaudeCodeCLI.Turn] { recorded.withLock { $0 } }

  func run(_ turn: ClaudeCodeCLI.Turn) async throws -> ClaudeCodeResult {
    recorded.withLock { $0.append(turn) }
    return try outcome.get()
  }
}

extension ClaudeCodeResult {
  static func make(
    subtype: Subtype = .success, isError: Bool = false, text: String? = nil,
    structuredOutput: Data? = nil
  ) -> ClaudeCodeResult {
    ClaudeCodeResult(
      sessionID: "abc", subtype: subtype, isError: isError, text: text,
      structuredOutput: structuredOutput, costUSD: 0.01, turns: 2, duration: .seconds(3),
      usage: .init(
        inputTokens: 1, outputTokens: 1, cacheCreationInputTokens: 0, cacheReadInputTokens: 0),
      terminalReason: .completed, permissionDenials: 0)
  }
}
