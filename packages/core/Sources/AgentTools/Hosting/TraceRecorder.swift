import CrampetDevice
import CrampetPrimitives
import Foundation
import Synchronization

/// One tool session's `InteractionTrace`, in memory: `DeviceTools` records the agent's calls into
/// it, the host the human's replies. Every string is redacted through `scope` as it is recorded,
/// screens included (boundary 7). Persisting and logging it is the host's, from `trace`.
public final class TraceRecorder: Sendable {
  public let scope: SecretScope
  private let entries = Mutex(InteractionTrace())
  private let left = Mutex<ScreenLeft?>(nil)

  /// The screen the latest action left, unredacted: only ever compared and checked, never kept.
  public struct ScreenLeft: Sendable {
    /// The action's index in `trace.entries`.
    public let entry: Int
    public let screen: Snapshot
  }

  public init(scope: SecretScope) {
    self.scope = scope
  }

  /// A copy of what was recorded so far.
  public var trace: InteractionTrace { entries.withLock { $0 } }

  /// What the latest action left, when it took a snapshot of it.
  public var screenLeft: ScreenLeft? { left.withLock { $0 } }

  /// Forgets what was recorded: a rejected recording starts over from a clean launch, and the
  /// draft is written from the new one only.
  public func restart() {
    entries.withLock { $0 = InteractionTrace() }
    left.withLock { $0 = nil }
  }

  /// The human's feedback or answer, as the agent gets it.
  public func record(user text: String) {
    record(.user(at: Date(), text: scope.redaction.redacting(text)))
  }

  /// A device tool call, its target `ref` resolved on `screen`, the one the call started from;
  /// `leaving` is the screen it ended on. Not recorded when the call needs an element and `ref`
  /// isn't on `screen`: the trace has nothing to name.
  func record(
    at: Date, _ kind: InteractionTrace.Action.Kind, on target: (ref: ElementRef, screen: Snapshot)?,
    outcome: InteractionTrace.Action.Outcome, leaving: Snapshot? = nil
  ) {
    let redaction = scope.redaction
    let resolved = target.flatMap { target in
      InteractionTrace.Target(target.ref, on: target.screen.redactingSecrets(scope.resolved))
    }
    let outcome: InteractionTrace.Action.Outcome =
      if case .failed(let message) = outcome {
        .failed(message: redaction.redacting(message))
      } else {
        outcome
      }
    guard
      let action = try? InteractionTrace.Action(
        at: at, kind.redacting(redaction), on: resolved, outcome: outcome)
    else { return }
    // One lock order, entries then the screen, so `screenLeft` never names another entry.
    entries.withLock { trace in
      trace.append(.action(action))
      let entry = trace.entries.count - 1
      left.withLock { $0 = leaving.map { ScreenLeft(entry: entry, screen: $0) } }
    }
  }

  /// Redacts nothing itself: the entries `DeviceTools` builds are redacted already.
  func record(_ entry: InteractionTrace.Entry) {
    entries.withLock { $0.append(entry) }
  }
}

extension InteractionTrace.Action.Kind {
  /// With the text the agent sent redacted: it never saw a secret's value, but its text can still
  /// hold one (a variable with the same value), and the trace leaves the process.
  fileprivate func redacting(_ redaction: SecretRedaction) -> Self {
    switch self {
    case .fill(let text): .fill(text: redaction.redacting(text))
    case .handleAlert(.tap(let button)):
      .handleAlert(response: .tap(button: redaction.redacting(button)))
    case .waitFor(let state, let text, let waited):
      .waitFor(state: state, text: text.map(redaction.redacting), waited: waited)
    case .tap, .longPress, .fillSecret, .scroll, .swipe, .back, .hideKeyboard, .handleAlert,
      .relaunch:
      self
    }
  }
}
