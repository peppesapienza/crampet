import CrampetPrimitives
import Synchronization

/// The secrets one tool session has resolved, by name (boundary 7). `fill_secret` adds to it, and
/// `AgentToolServer` redacts every result of the session through it, whichever tool returned it.
/// Anything else that records the session (the `InteractionTrace` recorder, #27; the authoring
/// event log) must redact through the same scope. Printing it shows the names, never the values.
public final class SecretScope: Sendable {
  private let values = Mutex<[String: String]>([:])

  public init() {}

  /// The secrets resolved so far, by name: what `Snapshot.redactingSecrets` and
  /// `LoggedEvent.redactingSecrets` take. A copy, so read it again for each thing you redact.
  public var resolved: [String: String] { values.withLock { $0 } }

  public var redaction: SecretRedaction { SecretRedaction(resolved) }

  /// Only the tool layer resolves a secret, so only it adds one.
  func add(_ value: String, named name: String) {
    values.withLock { $0[name] = value }
  }
}

extension SecretScope: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
  public var description: String {
    "SecretScope(\(resolved.keys.sorted().joined(separator: ", ")))"
  }
  public var debugDescription: String { description }
  public var customMirror: Mirror {
    Mirror(self, children: ["names": resolved.keys.sorted()])
  }
}
