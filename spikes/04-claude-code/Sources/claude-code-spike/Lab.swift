import CrampetAgentTools
import CrampetAgents
import CrampetProcesses
import Foundation
import Synchronization

/// Runs turns for the scenarios and records what happened: events, the tool calls the MCP server
/// saw, wall-clock time, and the time to stop after a cancel.
struct Lab: Sendable {
  let backend: ClaudeCodeCLI
  let tools: AgentToolServer
  let output: URL
  let model: String

  struct Outcome: Sendable {
    var result: ClaudeCodeResult?
    var events: [ClaudeCodeEvent] = []
    var serverCalls: [String] = []
    var wallClock: Duration = .zero
    /// From `cancel()` to `run` returning, when the turn was cancelled.
    var stopTime: Duration?
    var error: (any Error)?

    var session: ClaudeCodeEvent.Session? {
      events.lazy.compactMap { if case .started(let session) = $0 { session } else { nil } }.first
    }

    /// Tool names the model called, in order.
    var toolUses: [String] {
      events.flatMap { event -> [String] in
        guard case .assistant(let content) = event else { return [] }
        return content.compactMap { if case .toolUse(_, let name, _) = $0 { name } else { nil } }
      }
    }

    var text: String {
      events.flatMap { event -> [String] in
        guard case .assistant(let content) = event else { return [] }
        return content.compactMap { if case .text(let text) = $0 { text } else { nil } }
      }.joined(separator: "\n")
    }

    var metrics: String {
      guard let result else { return "no result; wall-clock \(wallClock.seconds)" }
      return
        "\(result.turns) turns · $\(String(format: "%.4f", result.costUSD)) · "
        + "\(result.duration.seconds) in claude, \(wallClock.seconds) wall-clock · "
        + "tokens in \(result.usage.inputTokens) + cache write "
        + "\(result.usage.cacheCreationInputTokens) + cache read "
        + "\(result.usage.cacheReadInputTokens), out \(result.usage.outputTokens)"
    }
  }

  /// Runs one turn. With `cancelAfterToolCalls`, cancels it once the model has made that many
  /// tool calls.
  func turn(
    _ name: String,
    prompt: String,
    conversation: ClaudeCodeCLI.Turn.Conversation = .new(UUID()),
    systemPrompt: ClaudeCodeCLI.Turn.SystemPrompt? = nil,
    withTools: Bool = true,
    outputSchema: String? = nil,
    maxBudgetUSD: Double? = nil,
    maxTurns: Int? = nil,
    cancelAfterToolCalls: Int? = nil
  ) async throws -> Outcome {
    let placeholders = PlaceholderTools()
    let endpoint = try await tools.openSession(try placeholders.tools())
    defer { Task { await tools.closeSession(endpoint) } }

    let turn = ClaudeCodeCLI.Turn(
      prompt: prompt, conversation: conversation, model: ClaudeModel(rawValue: model),
      systemPrompt: systemPrompt,
      mcpServer: withTools ? .init(url: endpoint.url, token: endpoint.token) : nil,
      outputSchema: outputSchema, maxBudgetUSD: maxBudgetUSD, maxTurns: maxTurns,
      workingDirectory: output.appending(path: "work/\(name)", directoryHint: .isDirectory))

    let events = Mutex<[ClaudeCodeEvent]>([])
    let (threshold, reached) = AsyncStream.makeStream(of: Void.self)
    let backend = backend
    let clock = ContinuousClock()
    let start = clock.now
    let task = Task {
      try await backend.run(turn) { event in
        let toolCalls = events.withLock { events in
          events.append(event)
          return events.count {
            if case .assistant(let content) = $0 {
              content.contains(where: \.isToolUse)
            } else {
              false
            }
          }
        }
        if let cancelAfterToolCalls, toolCalls >= cancelAfterToolCalls { reached.yield() }
      }
    }

    var outcome = Outcome()
    if cancelAfterToolCalls != nil {
      // Whichever comes first: the threshold, or the turn ending on its own.
      let watcher = Task {
        for await _ in threshold { return true }
        return false
      }
      Task {
        _ = try? await task.value
        reached.finish()
      }
      if await watcher.value {
        let cancelled = clock.now
        task.cancel()
        _ = try? await task.value
        outcome.stopTime = clock.now - cancelled
      }
    }
    do {
      outcome.result = try await task.value
    } catch {
      outcome.error = error
    }
    outcome.wallClock = clock.now - start
    outcome.events = events.withLock { $0 }
    outcome.serverCalls = placeholders.calls
    try log(name, outcome)
    return outcome
  }

  private func log(_ name: String, _ outcome: Outcome) throws {
    let lines = outcome.events.map { "\($0)" } + ["server calls: \(outcome.serverCalls)"]
    try lines.joined(separator: "\n").write(
      to: output.appending(path: "\(name).events.txt"), atomically: true, encoding: .utf8)
  }
}

extension ClaudeCodeEvent.Content {
  var isToolUse: Bool { if case .toolUse = self { true } else { false } }
}

extension Duration {
  var seconds: String {
    let (seconds, attoseconds) = components
    return String(format: "%.1f s", Double(seconds) + Double(attoseconds) / 1e18)
  }
}
