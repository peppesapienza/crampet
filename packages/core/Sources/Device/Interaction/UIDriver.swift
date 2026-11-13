import CrampetPrimitives
import Foundation

/// Drives an app's UI from inside the device (iOS: CrampetDriver over HTTP); `DeviceSession`
/// builds on it. Everything outside the UI is `DeviceLifecycle`'s.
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
  /// renumbers them for the session. Without `includingSystemSurfaces` the driver doesn't look for
  /// them (20–50 ms of a snapshot on iOS) and `system` is empty, whatever shows.
  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot

  /// Re-resolves `target` by identity *now* and acts on it. Throws `TARGET_NOT_FOUND`,
  /// `TARGET_AMBIGUOUS`, `TARGET_MOVED` or `TARGET_NOT_HITTABLE` rather than guess, `NOT_FOCUSED`
  /// when the target doesn't take keyboard focus (text never goes into another field), and
  /// `APP_NOT_RUNNING` unless the app is in the foreground.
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
  /// Does nothing when no keyboard shows; `KEYBOARD_NOT_READY` when it stays minimized (D53).
  func hideKeyboard(in appID: String) async throws

  /// One picture of the screen, `scale` of its pixels (in (0, 1]). Only for `ScreenFrames`, which
  /// polls it; a driver that can't mirror the screen throws `UNSUPPORTED`.
  func screenFrame(scale: Double) async throws -> DeviceFrame
}

extension UIDriver {
  /// The app's screen with its system surfaces.
  public func snapshot(of appID: String, generation: Int) async throws -> Snapshot {
    try await snapshot(of: appID, generation: generation, includingSystemSurfaces: true)
  }

  public func screenFrame(scale: Double) async throws -> DeviceFrame {
    throw CrampetError(code: .unsupported, message: "This driver can't mirror the screen")
  }
}
