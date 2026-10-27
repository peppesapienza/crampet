/// Runs one agent turn. `ClaudeCodeCLI` is the only backend (ADR-0007), so a turn is still
/// Claude Code's; it gets generalised, with an ADR, when a second backend arrives. Roles take this
/// instead of the CLI so tests can replace it.
public protocol AgentBackend: Sendable {
  /// - Returns: The turn's result, failed turns included (`ClaudeCodeResult.isError`).
  func run(
    _ turn: ClaudeCodeCLI.Turn,
    onEvent: @escaping @Sendable (ClaudeCodeEvent) async -> Void
  ) async throws -> ClaudeCodeResult
}

extension ClaudeCodeCLI: AgentBackend {}
