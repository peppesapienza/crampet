import CrampetDevice
import CrampetPrimitives
import CrampetProjects
import Foundation
import Synchronization

/// The device tools an agent drives an app with (docs/06-agents.md §2), on one `DeviceSession`:
/// `observe`, `tap`, `fill`, `hide_keyboard` and `finish`, the navigation tools of
/// `DeviceTools+Navigation`, and `fill_secret` when given a `SecretProvider`. Actions return the screen they settled on, with fresh refs, so the
/// agent needn't `observe` after each one; refusals (a stale ref, `TARGET_NOT_FOUND`…) come back as
/// error results the agent can recover from.
public final class DeviceTools: Sendable {
  public let session: DeviceSession
  private let summary = Mutex<String?>(nil)
  let relauncher: (any AppRelauncher)?
  let secrets: (any SecretProvider)?
  /// The secrets `fill_secret` has resolved, by name: what every result is redacted of.
  let resolved = Mutex<[String: String]>([:])

  /// - Parameters:
  ///   - relauncher: How the host launches the app again; without one there is no `relaunch` tool.
  ///   - secrets: Where `fill_secret` resolves a name; without one there is no `fill_secret` tool.
  public init(
    session: DeviceSession, relauncher: (any AppRelauncher)? = nil,
    secrets: (any SecretProvider)? = nil
  ) {
    self.session = session
    self.relauncher = relauncher
    self.secrets = secrets
  }

  /// What the agent passed to `finish`, once it has.
  public var finishSummary: String? { summary.withLock { $0 } }

  struct Empty: Decodable, Sendable {}
  struct Ref: Decodable, Sendable { let ref: String }
  struct Fill: Decodable, Sendable {
    let ref: String
    let text: String
  }
  struct Finish: Decodable, Sendable { let summary: String }

  /// Every result is redacted of the secrets resolved so far: a field shows what was typed into it
  /// (boundary 7).
  public func tools() throws -> [AgentTool] {
    var tools = try deviceTools()
    if let fillSecret = try fillSecretTool() { tools.append(fillSecret) }
    return tools.map { tool in
      tool.mappingOutput { [self] output in
        output.redacting(SecretRedaction(resolved.withLock { $0 }))
      }
    }
  }

  private func deviceTools() throws -> [AgentTool] {
    let session = session
    return [
      try AgentTool(
        name: "observe",
        description: """
          Returns the current screen: one line per element, with a ref (e12) to act on. Actions \
          already return the new screen, so call this only to look again.
          """,
        inputSchema: Self.noArguments,
        arguments: Empty.self
      ) { _ in
        .text(try await session.observe().agentView().description)
      },
      try AgentTool(
        name: "tap",
        description: """
          Taps an element by its ref from the most recent screen. Returns the screen once it \
          settles, or says nothing changed.
          """,
        inputSchema: Self.refSchema(extra: ""), arguments: Ref.self
      ) { arguments in
        let ref = ElementRef(rawValue: arguments.ref)
        return .text("Tapped \(ref). " + Self.describe(try await session.tap(ref)))
      },
      try AgentTool(
        name: "fill",
        description: """
          Replaces the text of a text field (by ref from the most recent screen) with `text`; it \
          focuses the field itself. Returns the screen once it settles.
          """,
        inputSchema: Self.refSchema(extra: #","text":{"type":"string"}"#, required: "text"),
        arguments: Fill.self
      ) { arguments in
        let ref = ElementRef(rawValue: arguments.ref)
        return .text(
          "Filled \(ref). " + Self.describe(try await session.fill(ref, with: arguments.text)))
      },
      try AgentTool(
        name: "hide_keyboard",
        description: "Hides the on-screen keyboard. Returns the screen once it settles.",
        inputSchema: Self.noArguments,
        arguments: Empty.self
      ) { _ in
        .text("Hid the keyboard. " + Self.describe(try await session.hideKeyboard()))
      },
      try AgentTool(
        name: "finish",
        description: """
          Ends the task with a one-sentence summary of what you did and what the screen shows \
          now, or of what blocked you. End your turn right after.
          """,
        inputSchema: #"""
          {"type":"object","properties":{"summary":{"type":"string"}},"required":["summary"],
           "additionalProperties":false}
          """#,
        arguments: Finish.self
      ) { [self] arguments in
        summary.withLock { $0 = arguments.summary }
        return .text("Recorded. End your turn now.")
      },
    ] + (try navigationTools())
  }

  static func describe(_ report: DeviceSession.ActionReport) -> String {
    let view = report.snapshot.agentView().description
    return report.changed
      ? "The screen changed:\n\(view)"
      : "Nothing visible changed. The screen is:\n\(view)"
  }

  static let refProperty = #"{"type":"string","pattern":"^e[0-9]+$"}"#

  static func refSchema(extra: String, required: String? = nil) -> String {
    let requiredKeys = (["\"ref\""] + [required.map { "\"\($0)\"" }].compactMap(\.self))
      .joined(separator: ",")
    return #"{"type":"object","properties":{"ref":"# + refProperty + extra + #"},"required":["#
      + requiredKeys + #"],"additionalProperties":false}"#
  }
}
