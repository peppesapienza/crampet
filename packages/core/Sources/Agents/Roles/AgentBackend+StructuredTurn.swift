import CrampetPrimitives
import Foundation

extension AgentBackend {
  /// Runs a structured role's one turn, with no tools, and returns its JSON answer.
  /// - Parameters:
  ///   - name: Who answers, as error messages name it ("The Planner").
  ///   - scratchDirectory: Holds the role's working directory, always the same one so Claude
  ///     Code's transcripts of its calls land in one folder.
  ///   - malformed: The role's `AGENT_OUTPUT_INVALID` error, for a turn that answered in prose.
  func structuredAnswer(
    of role: AgentRole, named name: String, prompt: String, model: ClaudeModel,
    maxBudgetUSD: Double?, scratchDirectory: URL, malformed: (String) -> CrampetError
  ) async throws -> Data {
    let turn = ClaudeCodeCLI.Turn(
      prompt: prompt,
      model: model,
      systemPrompt: .replacing(try role.systemPrompt()),
      outputSchema: try role.outputSchema(),
      maxBudgetUSD: maxBudgetUSD,
      workingDirectory: scratchDirectory.appending(path: role.rawValue, directoryHint: .isDirectory)
    )
    let result = try await run(turn)
    // A cancelled turn still reports a result, which isn't an answer.
    try Task.checkCancellation()
    return try result.structuredAnswer(of: name, malformed: malformed)
  }
}

extension ClaudeCodeResult {
  /// Throws when the turn didn't run to its end: `BUDGET_EXCEEDED` when Claude Code's caps stopped
  /// it, `AGENT_BACKEND_UNAVAILABLE` when it failed (a bad key, an API error).
  /// - Parameter name: Who ran the turn, as error messages name it ("The Planner").
  func checkCompleted(by name: String) throws {
    if let subtype, subtype == .errorMaxBudgetUSD || subtype == .errorMaxTurns {
      throw CrampetError(
        code: .budgetExceeded, message: "\(name) stopped before it answered (\(subtype))")
    }
    guard !isError else {
      throw CrampetError(
        code: .agentBackendUnavailable,
        message: "\(name)'s turn failed: \(text ?? "no reason given")",
        hint: "Check the agent sign-in in Settings, or run `crampet doctor`")
    }
  }

  fileprivate func structuredAnswer(
    of name: String, malformed: (String) -> CrampetError
  ) throws -> Data {
    try checkCompleted(by: name)
    guard let structuredOutput else {
      throw malformed("It answered without the structured answer.")
    }
    return structuredOutput
  }
}

extension [String] {
  /// The lines in a `<tag>`, `(none)` when empty: how a role's prompt marks text as data. Every
  /// closing tag inside is broken up, so the data can't end a section (screen text reaches the
  /// prompts through the Operator's summary).
  func section(_ tag: String) -> String {
    let body = isEmpty ? "(none)" : joined(separator: "\n")
    return "<\(tag)>\n\(body.replacing("</", with: "<\\/"))\n</\(tag)>"
  }
}
