import Foundation
import MCP
import Synchronization

@testable import CrampetAgents

#if canImport(FoundationNetworking)
  import FoundationNetworking
#endif

/// An agent backend that plays a script per role, recognised by its working directory: the
/// Planner's answers and the Synthesiser pass's in turn, and Operator turns that call Crampet's
/// tools over MCP as `claude` would, through the turn's endpoint.
final class ScriptedAgents: AgentBackend {
  /// One Operator turn: tool calls on the session's MCP endpoint.
  typealias OperatorTurn = @Sendable (Client) async throws -> Void

  private struct Script {
    var plans: [String]
    var reviews: [String]
    var turns: [OperatorTurn]
    var received: [ClaudeCodeCLI.Turn] = []
  }

  private let script: Mutex<Script>

  /// - Parameters:
  ///   - plans: The Planner's structured answers, as JSON, one per call.
  ///   - reviews: The Synthesiser pass's; once they run out, an answer that isn't a patch.
  init(plans: [String], reviews: [String] = [], operatorTurns: [OperatorTurn]) {
    script = Mutex(Script(plans: plans, reviews: reviews, turns: operatorTurns))
  }

  var received: [ClaudeCodeCLI.Turn] { script.withLock(\.received) }

  func turns(of role: String) -> [ClaudeCodeCLI.Turn] {
    received.filter { $0.workingDirectory.lastPathComponent == role }
  }

  func run(_ turn: ClaudeCodeCLI.Turn) async throws -> ClaudeCodeResult {
    try await run(turn, onEvent: { _ in })
  }

  func run(
    _ turn: ClaudeCodeCLI.Turn, onEvent: @escaping @Sendable (ClaudeCodeEvent) async -> Void
  ) async throws -> ClaudeCodeResult {
    let role = turn.workingDirectory.lastPathComponent
    script.withLock { $0.received.append(turn) }
    switch role {
    case "planner":
      let plan = script.withLock { $0.plans.isEmpty ? nil : $0.plans.removeFirst() }
      return .scripted(structuredOutput: Data((plan ?? "{}").utf8))
    case "synthesizer":
      let review = script.withLock { $0.reviews.isEmpty ? nil : $0.reviews.removeFirst() }
      return .scripted(structuredOutput: Data((review ?? #"{"nope":1}"#).utf8))
    default:
      guard let server = turn.mcpServer,
        let next = script.withLock({ $0.turns.isEmpty ? nil : $0.turns.removeFirst() })
      else { return .scripted(text: "I have nothing to do.") }
      await onEvent(
        .started(
          .init(
            id: "abc", model: "claude-sonnet-5-5", version: "2.1.289",
            tools: ["mcp__crampet__observe"], mcpServers: [server.name: .connected],
            capabilities: [], plugins: [], apiKeySource: "none")))
      await onEvent(.assistant([.text("Looking at the screen.")]))
      let client = try await Client.connected(to: server.url, token: server.token)
      try await next(client)
      await client.disconnect()
      return .scripted(text: "Done.")
    }
  }
}

extension ClaudeCodeResult {
  static func scripted(text: String? = nil, structuredOutput: Data? = nil) -> ClaudeCodeResult {
    ClaudeCodeResult(
      sessionID: "abc", subtype: .success, isError: false, text: text,
      structuredOutput: structuredOutput, costUSD: 0.01, turns: 2, duration: .seconds(3),
      usage: .init(
        inputTokens: 1, outputTokens: 1, cacheCreationInputTokens: 0, cacheReadInputTokens: 0),
      terminalReason: .completed, permissionDenials: 0)
  }
}

extension Client {
  /// An MCP SDK client, initialized against `url` with its bearer token.
  static func connected(to url: URL, token: String) async throws -> Client {
    let transport = HTTPClientTransport(endpoint: url, streaming: false) { request in
      var request = request
      request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
      return request
    }
    let client = Client(name: "test", version: "1")
    _ = try await client.connect(transport: transport)
    return client
  }

  /// Calls `tool` and returns its text, whether or not it's an error result.
  @discardableResult
  func call(_ tool: String, _ arguments: [String: Value] = [:]) async throws -> String {
    let result = try await callTool(name: tool, arguments: arguments)
    return result.content.compactMap {
      if case .text(let text, _, _) = $0 { text } else { nil }
    }.joined(separator: "\n")
  }
}
