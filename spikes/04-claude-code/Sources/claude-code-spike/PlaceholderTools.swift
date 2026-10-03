import CrampetAgentTools
import Foundation
import Synchronization

/// Stand-ins for the device tools: enough to see Claude Code discover, call and stop on MCP tools.
/// A two-screen app: tapping "Sign in" (e2) on Welcome opens Sign in. Every call is appended to
/// `calls`.
final class PlaceholderTools: Sendable {
  private let recorded = Mutex<[String]>([])
  private let onSignIn = Mutex(false)

  static let welcome = """
    app "Sample" screen=Welcome
    e1 staticText "Welcome to Sample"
    e2 button "Sign in"
    e3 button "Create account"
    """
  static let signIn = """
    app "Sample" screen=Sign in
    e1 button "Back"
    e2 staticText "Sign in"
    e3 textField "Email"
    e4 secureTextField "Password"
    e5 button "Continue" disabled
    """

  var calls: [String] { recorded.withLock { $0 } }

  struct Empty: Decodable, Sendable {}
  struct Ref: Decodable, Sendable { let ref: String }
  struct Finish: Decodable, Sendable { let summary: String }

  func tools() throws -> [AgentTool] {
    [
      try AgentTool(
        name: "observe",
        description: "Returns the current screen as a compact tree. Elements have refs like e3.",
        inputSchema: #"{"type":"object","properties":{},"additionalProperties":false}"#,
        arguments: Empty.self
      ) { [self] _ in
        record("observe")
        return .text(onSignIn.withLock { $0 } ? Self.signIn : Self.welcome)
      },
      try AgentTool(
        name: "tap",
        description: "Taps the element with the given ref from the latest observe.",
        inputSchema: #"""
          {"type":"object","properties":{"ref":{"type":"string","pattern":"^e[0-9]+$"}},
           "required":["ref"],"additionalProperties":false}
          """#,
        arguments: Ref.self
      ) { [self] arguments in
        record("tap \(arguments.ref)")
        onSignIn.withLock { onSignIn in
          if !onSignIn, arguments.ref == "e2" {
            onSignIn = true
          } else if onSignIn, arguments.ref == "e1" {
            onSignIn = false
          }
        }
        return .text("Tapped \(arguments.ref). Call observe to see the new screen.")
      },
      try AgentTool(
        name: "finish",
        description: "Ends the exploration with a one-sentence summary. End your turn after it.",
        inputSchema: #"""
          {"type":"object","properties":{"summary":{"type":"string"}},"required":["summary"],
           "additionalProperties":false}
          """#,
        arguments: Finish.self
      ) { [self] arguments in
        record("finish \(arguments.summary)")
        return .text("Recorded. End your turn now.")
      },
    ]
  }

  private func record(_ call: String) {
    recorded.withLock { $0.append(call) }
  }
}
