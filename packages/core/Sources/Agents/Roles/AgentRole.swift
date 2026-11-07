import CrampetPrimitives
import Foundation

/// The agent roles of docs/06-agents.md §1, each with its system prompt (a resource in `Prompts/`)
/// and default model.
public enum AgentRole: String, Sendable, CaseIterable {
  /// Turns the user's intent into a plan to review. One structured call, no tools.
  case planner

  /// Drives the app through the device tools to complete a task.
  case `operator`

  /// The Synthesiser pass: polishes the deterministic draft as a patch. One structured call, no
  /// tools.
  case synthesizer

  /// The model a role runs on unless the project's config says otherwise (docs/06-agents.md §4): the
  /// latest Sonnet, which in spike S5 completed the Operator task as reliably as Haiku, faster and
  /// for less. An alias, so it follows new Sonnet releases.
  public var defaultModel: ClaudeModel {
    switch self {
    case .planner, .operator, .synthesizer: .sonnet
    }
  }

  /// The role's system prompt, sent with `--system-prompt` (replacing Claude Code's default).
  public func systemPrompt() throws -> String {
    try resource(rawValue, "md")
  }

  /// The JSON Schema of the role's structured answer, for `--json-schema`; `nil` for a role that
  /// ends through a tool.
  public func outputSchema() throws -> String? {
    switch self {
    case .planner, .synthesizer: try resource("\(rawValue).schema", "json")
    case .operator: nil
    }
  }

  private func resource(_ name: String, _ fileExtension: String) throws -> String {
    guard
      let url = Bundle.module.url(
        forResource: name, withExtension: fileExtension, subdirectory: "Prompts")
    else {
      throw CrampetError(
        code: .internal, message: "The \(rawValue) role's \(name).\(fileExtension) is missing")
    }
    return try String(contentsOf: url, encoding: .utf8)
  }
}
