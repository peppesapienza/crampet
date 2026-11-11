import CrampetPrimitives
import Foundation

/// What an agent did on the device in one session, in order: AgentTools records it
/// (`TraceRecorder`) and Engine keeps it in the session's folder; Authoring's `Synthesizer` turns it
/// into a flow draft, and Healing reads it as evidence (ADR-0010). Its strings are redacted through
/// the session's secret scope before they're recorded (boundary 7).
public struct InteractionTrace: Hashable, Sendable, Codable {
  public private(set) var entries: [Entry]

  public init(_ entries: [Entry] = []) {
    self.entries = entries
  }

  public mutating func append(_ entry: Entry) {
    entries.append(entry)
  }

  public enum Entry: Hashable, Sendable, Codable {
    case action(Action)
    /// The Operator declared a plan step done (`mark_step`): the actions since the last boundary
    /// are that step's.
    case stepBoundary(at: Date, intent: String)
    /// The agent ended a turn with `finish`. After a rejected recording a later one replaces it.
    case finish(Finish)
    /// The agent's narration, shown in the UI.
    case note(at: Date, text: String)
    /// The human's feedback and answers.
    case user(at: Date, text: String)
  }
}

extension InteractionTrace {
  /// An element the agent picked: its fingerprint and the screen it was picked from, so synthesis
  /// can check that a selector matches it alone (D33, D69).
  public struct Target: Hashable, Sendable, Codable {
    public let fingerprint: ElementFingerprint
    /// Redacted (`Snapshot.redactingSecrets`), as the fingerprint is.
    public let screen: Snapshot

    public init(_ fingerprint: ElementFingerprint, on screen: Snapshot) {
      self.fingerprint = fingerprint
      self.screen = screen
    }

    /// The element `ref` of `screen`; `nil` when the screen doesn't have it.
    public init?(_ ref: ElementRef, on screen: Snapshot) {
      guard let fingerprint = screen.fingerprint(of: ref) else { return nil }
      self.init(fingerprint, on: screen)
    }
  }

  /// One device tool call that acts or waits (`observe` and `screenshot` aren't recorded here).
  public struct Action: Hashable, Sendable, Codable {
    public let at: Date
    public let kind: Kind
    /// The element acted on, as the screen showed it before the action. A `wait_for` that goes
    /// by text has one only if the text was on screen; `scroll` and `swipe` only for a container.
    public let target: Target?
    public let outcome: Outcome

    /// - Throws: `INVALID_ARGS` when a tool that acts on an element (`tap`, `long_press`, `fill`,
    ///   `fill_secret`, `back`) has no target.
    public init(at: Date, _ kind: Kind, on target: Target? = nil, outcome: Outcome) throws {
      self.at = at
      self.kind = kind
      self.target = target
      self.outcome = outcome
      if kind.needsTarget, target == nil {
        throw CrampetError(
          code: .invalidArguments, message: "A traced `\(kind.tool)` needs the element it acted on")
      }
    }

    public enum Kind: Hashable, Sendable, Codable {
      case tap
      case longPress
      /// The text as the agent sent it: never a secret, which goes through `fillSecret`.
      case fill(text: String)
      case fillSecret(name: String)
      case scroll(direction: DeviceSession.ScrollDirection)
      case swipe(direction: DeviceSession.ScrollDirection)
      /// iOS: a tap on the navigation bar's back button, the target.
      case back
      case hideKeyboard
      case handleAlert(response: AlertResponse)
      /// `waited` is how long it took until the element showed or went, or until it gave up.
      case waitFor(state: WaitState, text: String?, waited: Duration)
      /// The app quit and launched again; with `clearState`, reinstalled first, with no data.
      case relaunch(clearState: Bool)

      /// The device tool's name.
      public var tool: String {
        switch self {
        case .tap: "tap"
        case .longPress: "long_press"
        case .fill: "fill"
        case .fillSecret: "fill_secret"
        case .scroll: "scroll"
        case .swipe: "swipe"
        case .back: "back"
        case .hideKeyboard: "hide_keyboard"
        case .handleAlert: "handle_alert"
        case .waitFor: "wait_for"
        case .relaunch: "relaunch"
        }
      }

      var needsTarget: Bool {
        switch self {
        case .tap, .longPress, .fill, .fillSecret, .back: true
        case .scroll, .swipe, .hideKeyboard, .handleAlert, .waitFor, .relaunch: false
        }
      }
    }

    public enum AlertResponse: Hashable, Sendable, Codable {
      case accept
      case dismiss
      case tap(button: String)
    }

    public enum WaitState: String, Hashable, Sendable, Codable {
      case visible, gone
    }

    public enum Outcome: Hashable, Sendable, Codable {
      /// The screen changed and settled (D9).
      case changed
      case unchanged
      /// A `wait_for` gave up.
      case timedOut
      /// The tool refused or the device failed (a stale ref, `TARGET_NOT_FOUND`); redacted.
      case failed(message: String)
    }
  }

  /// What the agent passed to `finish`, with each proposed assertion's element resolved (D68).
  public struct Finish: Hashable, Sendable, Codable {
    public let at: Date
    public let summary: String
    public let assertions: [ProposedAssertion]

    public init(at: Date, summary: String, assertions: [ProposedAssertion] = []) {
      self.at = at
      self.summary = summary
      self.assertions = assertions
    }
  }

  /// A check the agent suggests ending the flow with, on an element of the final screen.
  public struct ProposedAssertion: Hashable, Sendable, Codable {
    public enum Check: Hashable, Sendable, Codable {
      case visible
      /// The element's text is exactly this.
      case text(equals: String)
    }

    /// In words; it becomes the assertion step's intent.
    public let intent: String
    public let check: Check
    public let target: Target

    public init(_ intent: String, _ check: Check, on target: Target) {
      self.intent = intent
      self.check = check
      self.target = target
    }
  }
}
