import CrampetPrimitives
import Foundation

/// Drives an app's UI from inside the device (iOS: CrampetDriver over HTTP). The `Device` context's
/// port; `DeviceSession` builds on it. Everything outside the app's UI (boot, install, launch,
/// permissions, screenshots and other evidence) is `DeviceLifecycle`'s.
///
/// Errors are `CrampetError`s. App ids are platform app identifiers (a bundle id on iOS).
public protocol UIDriver: Sendable {
  /// Whether the driver answers, and what it runs on. Throws `DRIVER_UNAVAILABLE` (or `TIMEOUT`)
  /// when it doesn't answer, and `DRIVER_PROTOCOL_MISMATCH` when it speaks another protocol.
  func health() async throws -> UIDriverHealth

  /// Whether the app runs, and in the foreground. A launch returns before the driver sees the app
  /// in the foreground, so callers poll this after launching.
  func appState(of appID: String) async throws -> AppState

  /// Brings a running app to the foreground (launching it when it isn't running) and returns its
  /// state afterwards.
  func activate(_ appID: String) async throws -> AppState

  /// The app's screen, normalised. Its refs are only unique within the snapshot; `DeviceSession`
  /// renumbers them for the session.
  func snapshot(of appID: String, generation: Int) async throws -> Snapshot

  /// Re-resolves `target` by identity *now* and acts on it (docs/05-device-layer.md §1.1). Throws
  /// `TARGET_NOT_FOUND`, `TARGET_AMBIGUOUS`, `TARGET_MOVED` or `TARGET_NOT_HITTABLE` rather than
  /// guess; `NOT_FOCUSED` when text can't be typed; `APP_NOT_RUNNING` unless the app is in the
  /// foreground.
  func act(_ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration)
    async throws -> ActionOutcome

  /// A raw drag in screen coordinates, for gestures with no element (pull to refresh, dismissing
  /// a sheet). Never aimed at an element from a snapshot: element actions go through `act`.
  func swipe(from start: Point, to end: Point, duration: Duration) async throws

  /// The alert-style prompt showing (a system prompt such as a permission request first, then an
  /// alert or sheet of the app), waiting up to `timeout` for one to appear; `nil` when none does.
  func alert(in appID: String, timeout: Duration) async throws -> DeviceAlert?

  /// Answers the alert-style prompt showing (waiting up to `timeout` for one) and returns it as it
  /// was before. Throws `ALERT_NOT_FOUND` when none shows, and `TARGET_NOT_FOUND` when it has no
  /// such button.
  func handleAlert(_ action: DeviceAlert.Action, in appID: String, timeout: Duration) async throws
    -> DeviceAlert

  /// Throws `UNSUPPORTED` for a button this platform or device doesn't have (back on iOS).
  func pressButton(_ button: DeviceButton) async throws

  /// Dismisses the keyboard with a button that only does that; `UNSUPPORTED` when there's none.
  /// Does nothing when no keyboard shows.
  func hideKeyboard(in appID: String) async throws
}
