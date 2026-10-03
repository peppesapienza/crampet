import CrampetPrimitives
import Foundation

/// Drives an app's UI from inside the device (iOS: CrampetDriver over HTTP). The `Device` context's
/// port; `DeviceSession` builds on it.
public protocol UIDriver: Sendable {
  /// The app's screen, normalised, with refs numbered from `firstRef` (so refs stay unique across a
  /// session's snapshots).
  func snapshot(of appID: String, generation: Int, firstRef: Int) async throws -> Snapshot

  /// Re-resolves `target` by identity *now* and acts on it (docs/05-device-layer.md §1.1). Throws
  /// `TARGET_NOT_FOUND`, `TARGET_AMBIGUOUS`, `TARGET_MOVED` or `TARGET_NOT_HITTABLE` rather than
  /// guess.
  func act(_ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration)
    async throws -> ActionOutcome

  func hideKeyboard(in appID: String) async throws
}
