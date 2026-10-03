import CrampetPrimitives
import Foundation

/// The agent roles of docs/06-agents.md §1, each with its system prompt (a resource in `Prompts/`).
public enum AgentRole: String, Sendable, CaseIterable {
  /// Drives the app through the device tools to complete a task.
  case `operator`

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
