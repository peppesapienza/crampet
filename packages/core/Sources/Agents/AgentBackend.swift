/// Runs one agent turn. `ClaudeCodeCLI` is the only backend (ADR-0007), so a turn is still
/// Claude Code's; it gets generalised, with an ADR, when a second backend arrives. Roles take this
/// instead of the CLI so tests can replace it.
public protocol AgentBackend: Sendable {
  /// - Returns: The turn's result, failed turns included (`ClaudeCodeResult.isError`).
  func run(_ turn: ClaudeCodeCLI.Turn) async throws -> ClaudeCodeResult

  /// Runs `turn`, passing each event to `onEvent` as it arrives: what a tool-using role (the
  /// Operator) narrates and reads `system/init` from.
  func run(
    _ turn: ClaudeCodeCLI.Turn, onEvent: @escaping @Sendable (ClaudeCodeEvent) async -> Void
  ) async throws -> ClaudeCodeResult
}

extension AgentBackend {
  /// A backend with no event stream (a test fake) reports none.
  public func run(
    _ turn: ClaudeCodeCLI.Turn, onEvent: @escaping @Sendable (ClaudeCodeEvent) async -> Void
  ) async throws -> ClaudeCodeResult {
    try await run(turn)
  }
}

extension ClaudeCodeCLI: AgentBackend {
  public func run(_ turn: Turn) async throws -> ClaudeCodeResult {
    try await run(turn, onEvent: { _ in })
  }
}
