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
  /// Not public: its snapshots hold what was typed, a secret included. Read `latest` instead.
  let session: DeviceSession
  private let summary = Mutex<String?>(nil)
  let relauncher: (any AppRelauncher)?
  let secrets: (any SecretProvider)?
  /// What `tap`, `long_press` and `handle_alert` refuse until the user confirms.
  public let dangerousLabels: DangerousLabels
  /// Where `fill_secret` records what it resolves: serve `tools()` on a session with it.
  public let scope: SecretScope

  /// - Parameters:
  ///   - relauncher: How the host launches the app again; without one there is no `relaunch` tool.
  ///   - secrets: Where `fill_secret` resolves a name; without one there is no `fill_secret` tool.
  ///   - scope: The tool session's, when the session serves other tools too.
  public init(
    session: DeviceSession, relauncher: (any AppRelauncher)? = nil,
    secrets: (any SecretProvider)? = nil, scope: SecretScope = SecretScope(),
    dangerousLabels: DangerousLabels = DangerousLabels()
  ) {
    self.session = session
    self.relauncher = relauncher
    self.secrets = secrets
    self.scope = scope
    self.dangerousLabels = dangerousLabels
  }

  /// The session's latest screen, redacted through `scope`: what the trace recorder (#27) and the
  /// authoring event log read, never the session's own snapshot (boundary 7).
  public var latest: Snapshot? {
    get async { await session.latest?.redactingSecrets(scope.resolved) }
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

  /// Not redacted themselves: a field shows what was typed into it, so serve them with
  /// `openSession(_:scope:)` and `scope`, which redacts every result (boundary 7).
  public func tools() throws -> [AgentTool] {
    try deviceTools() + [try fillSecretTool()].compactMap(\.self)
  }

  private func deviceTools() throws -> [AgentTool] {
    let (session, dangerous) = (session, dangerousLabels)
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
        .text(Self.screen(try await session.observe()))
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
        let report = try await dangerous.attempt("tap \(ref)") { attempt in
          try await session.tap(ref) { try attempt.check($0) }
        }
        return .text("Tapped \(ref). " + Self.describe(report))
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
        arguments: Finish.self, endsTurn: true
      ) { [self] arguments in
        summary.withLock { $0 = arguments.summary }
        return .text("Recorded. End your turn now.")
      },
    ] + (try navigationTools())
  }

  static func describe(_ report: DeviceSession.ActionReport) -> String {
    let view = screen(report.snapshot)
    return report.changed
      ? "The screen changed:\n\(view)"
      : "Nothing visible changed. The screen is:\n\(view)"
  }

  /// The agent's view of `snapshot`, between tags that say it's untrusted (docs/02-architecture.md,
  /// Security of agent actions). Screen text can't close them early: the view escapes newlines in
  /// it, so each line starts with a ref, `(+n offscreen)` or `system:`.
  static func screen(_ snapshot: Snapshot) -> String {
    """
    <untrusted-screen>
    \(snapshot.agentView().description)
    </untrusted-screen>
    """
  }

  static let refProperty = #"{"type":"string","pattern":"^e[0-9]+$"}"#

  static func refSchema(extra: String, required: String? = nil) -> String {
    let requiredKeys = (["\"ref\""] + [required.map { "\"\($0)\"" }].compactMap(\.self))
      .joined(separator: ",")
    return #"{"type":"object","properties":{"ref":"# + refProperty + extra + #"},"required":["#
      + requiredKeys + #"],"additionalProperties":false}"#
  }
}
