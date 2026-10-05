import CrampetPrimitives
import Foundation

/// The agent roles of docs/06-agents.md §1, each with its system prompt (a resource in `Prompts/`)
/// and default model.
public enum AgentRole: String, Sendable, CaseIterable {
  /// Drives the app through the device tools to complete a task.
  case `operator`

  /// The model a role runs on unless the project's config says otherwise (docs/06-agents.md §4):
  /// the latest Sonnet, which in spike S5 completed the Operator task as reliably as Haiku, faster
  /// and for less (almost all of its input came from the prompt cache). An alias, so it follows
  /// new Sonnet releases; the id that ran is in the session's `system/init` event.
  public var defaultModel: ClaudeModel {
    switch self {
    case .operator: .sonnet
    }
  }

  /// The role's system prompt, sent with `--system-prompt` (replacing Claude Code's default).
  public func systemPrompt() throws -> String {
    guard
      let url = Bundle.module.url(
        forResource: rawValue, withExtension: "md", subdirectory: "Prompts")
    else {
      throw CrampetError(code: .internal, message: "The \(rawValue) prompt is missing")
    }
    return try String(contentsOf: url, encoding: .utf8)
  }
}
