import CrampetDevice
import CrampetPrimitives
import CrampetProjects
import Foundation
import Synchronization

/// The device tools an agent drives an app with (docs/06-agents.md §2), on one `DeviceSession`:
/// `observe`, `tap`, `fill`, `hide_keyboard`, the turn's ends `ask_user` and `finish`, the
/// navigation tools of `DeviceTools+Navigation`, `fill_secret` when given a `SecretProvider` and
/// `mark_step` when given a `TraceRecorder`. Actions return the screen they settled on, with fresh
/// refs, so the agent needn't `observe` after each one; refusals (a stale ref, `TARGET_NOT_FOUND`…)
/// come back as error results the agent can recover from.
public final class DeviceTools: Sendable {
  /// Not public: its snapshots hold what was typed, a secret included. Read `latest` instead.
  let session: DeviceSession
  private let turnEnd = Mutex<TurnEnd?>(nil)
  let relauncher: (any AppRelauncher)?
  let secrets: (any SecretProvider)?
  /// Where the calls that act or wait are recorded, with `mark_step` and `finish`.
  let recorder: TraceRecorder?
  /// What `tap`, `long_press` and `handle_alert` refuse until the user confirms.
  public let dangerousLabels: DangerousLabels
  /// Where `fill_secret` records what it resolves: serve `tools()` on a session with it.
  public let scope: SecretScope

  /// - Parameters:
  ///   - relauncher: How the host launches the app again; without one there is no `relaunch` tool.
  ///   - secrets: Where `fill_secret` resolves a name; without one there is no `fill_secret` tool.
  ///   - scope: The tool session's, when the session serves other tools too.
  ///   - recorder: Where the session's trace goes, on the same `scope`; without one nothing is
  ///     recorded and there is no `mark_step` tool (`crampet device`).
  public init(
    session: DeviceSession, relauncher: (any AppRelauncher)? = nil,
    secrets: (any SecretProvider)? = nil, scope: SecretScope = SecretScope(),
    recorder: TraceRecorder? = nil, dangerousLabels: DangerousLabels = DangerousLabels()
  ) {
    // Two scopes would leave the trace unredacted of what `fill_secret` typed (boundary 7).
    precondition(recorder.map { $0.scope === scope } ?? true, "The recorder's scope isn't `scope`")
    self.session = session
    self.relauncher = relauncher
    self.secrets = secrets
    self.scope = scope
    self.recorder = recorder
    self.dangerousLabels = dangerousLabels
  }

  /// The session's latest screen, redacted through `scope`: what the authoring event log reads,
  /// never the session's own snapshot (boundary 7).
  public var latest: Snapshot? {
    get async { await session.latest?.redactingSecrets(scope.resolved) }
  }

  /// How the agent ended its turn, redacted: the last `finish` or `ask_user` it called.
  public enum TurnEnd: Hashable, Sendable {
    /// `assertions` are the proposed assertions' intents, for review; the trace's `finish` entry
    /// has them with their elements (D68).
    case finished(summary: String, assertions: [String])
    case asked(question: String)
  }

  /// How the agent ended the turn that just ended, and forgets it for the next one; `nil` when it
  /// called neither `finish` nor `ask_user`.
  public func takeTurnEnd() -> TurnEnd? {
    turnEnd.withLock { end in
      defer { end = nil }
      return end
    }
  }

  /// Forgets what an earlier turn left unread, its end and the labels it was refused, so this
  /// turn's end and its question's confirmations are its own: a turn that threw or was cancelled
  /// after `finish` or `ask_user` leaves them behind.
  public func beginTurn() {
    turnEnd.withLock { $0 = nil }
    _ = dangerousLabels.takeRefused()
  }

  /// What `finish` and `ask_user` call: the last one of a turn counts.
  func end(_ turn: TurnEnd) {
    turnEnd.withLock { $0 = turn }
  }

  struct Empty: Decodable, Sendable {}
  struct Ref: Decodable, Sendable { let ref: String }
  struct Fill: Decodable, Sendable {
    let ref: String
    let text: String
  }
  struct MarkStep: Decodable, Sendable { let intent: String }
  struct AskUser: Decodable, Sendable { let question: String }
  struct Finish: Decodable, Sendable {
    struct Assertion: Decodable, Sendable {
      enum Check: String, Decodable, Sendable { case visible, text }
      let intent: String
      let ref: String
      let check: Check
      let text: String?
    }
    let summary: String
    let assertions: [Assertion]?
  }

  /// Not redacted themselves: a field shows what was typed into it, so serve them with
  /// `openSession(_:scope:)` and `scope`, which redacts every result (boundary 7).
  public func tools() throws -> [AgentTool] {
    try deviceTools() + [try fillSecretTool(), try markStepTool()].compactMap(\.self)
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
      ) { [self] arguments in
        let ref = ElementRef(rawValue: arguments.ref)
        let report = try await traced(.tap, on: ref) {
          try await dangerous.attempt("tap \(ref)") { attempt in
            try await session.tap(ref) { try attempt.check($0) }
          }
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
      ) { [self] arguments in
        let ref = ElementRef(rawValue: arguments.ref)
        let report = try await traced(.fill(text: arguments.text), on: ref) {
          try await session.fill(ref, with: arguments.text)
        }
        return .text("Filled \(ref). " + Self.describe(report))
      },
      try AgentTool(
        name: "hide_keyboard",
        description: "Hides the on-screen keyboard. Returns the screen once it settles.",
        inputSchema: Self.noArguments,
        arguments: Empty.self
      ) { [self] _ in
        let report = try await traced(.hideKeyboard) { try await session.hideKeyboard() }
        return .text("Hid the keyboard. " + Self.describe(report))
      },
      try askUserTool(),
      try finishTool(),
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
