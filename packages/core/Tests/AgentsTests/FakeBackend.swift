import Foundation
import Synchronization

@testable import CrampetAgents

/// A backend that answers every turn the same way and records the turns.
final class FakeBackend: AgentBackend {
  private let outcome: Result<ClaudeCodeResult, any Error>
  private let events: [ClaudeCodeEvent]
  /// Cancels the calling task before answering, like a turn interrupted near its end: the CLI
  /// still returns the result it reported.
  private let cancelsTurn: Bool
  private let recorded = Mutex<[ClaudeCodeCLI.Turn]>([])

  init(result: ClaudeCodeResult, events: [ClaudeCodeEvent] = [], cancelsTurn: Bool = false) {
    outcome = .success(result)
    self.events = events
    self.cancelsTurn = cancelsTurn
  }

  init(error: any Error, events: [ClaudeCodeEvent] = []) {
    outcome = .failure(error)
    self.events = events
    cancelsTurn = false
  }

  /// A backend whose turn ends with `answer` as its structured output.
  static func answering(_ answer: String) -> FakeBackend {
    FakeBackend(result: .make(structuredOutput: Data(answer.utf8)))
  }

  var turns: [ClaudeCodeCLI.Turn] { recorded.withLock { $0 } }

  func run(_ turn: ClaudeCodeCLI.Turn) async throws -> ClaudeCodeResult {
    try await run(turn, onEvent: { _ in })
  }

  func run(
    _ turn: ClaudeCodeCLI.Turn, onEvent: @escaping @Sendable (ClaudeCodeEvent) async -> Void
  ) async throws -> ClaudeCodeResult {
    recorded.withLock { $0.append(turn) }
    for event in events { await onEvent(event) }
    if cancelsTurn { withUnsafeCurrentTask { $0?.cancel() } }
    return try outcome.get()
  }
}

extension ClaudeCodeResult {
  static func make(
    subtype: Subtype = .success, isError: Bool = false, text: String? = nil,
    structuredOutput: Data? = nil, costUSD: Double = 0.01, turns: Int = 2
  ) -> ClaudeCodeResult {
    ClaudeCodeResult(
      sessionID: "abc", subtype: subtype, isError: isError, text: text,
      structuredOutput: structuredOutput, costUSD: costUSD, turns: turns, duration: .seconds(3),
      usage: .init(
        inputTokens: 1, outputTokens: 1, cacheCreationInputTokens: 0, cacheReadInputTokens: 0),
      terminalReason: .completed, permissionDenials: 0)
  }
}
