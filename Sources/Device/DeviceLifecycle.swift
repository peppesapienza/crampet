import Foundation

/// Device lifecycle outside the app's UI: find, boot, install, launch. iOS: `SimctlLifecycle` in
/// DeviceIOS; Android (future): adb/emulator. See docs/05-device-layer.md §1–2.
///
/// Errors are `CrampetError`s. App ids are platform app identifiers (a bundle id on iOS).
///
/// Later: `prepare(_:settings:)` (locale, appearance, status bar, animations),
/// `setPermission(_:_:appID:on:)`, `startVideo(on:to:)`, `appLogs(appID:on:since:)`,
/// `crashReports(appID:since:)`, `capabilities`.
public protocol DeviceLifecycle: Sendable {
  func list() async throws -> [DeviceInfo]

  /// Selects a device for `spec` (see `DeviceSpec.select(from:)`), boots it unless it already is,
  /// and returns once it has finished booting. Throws `DEVICE_NOT_FOUND` when nothing matches.
  func boot(_ spec: DeviceSpec) async throws -> DeviceID

  /// Does nothing when the device is already shut down.
  func shutdown(_ id: DeviceID) async throws

  /// Installs an app build (a `.app` bundle on iOS), replacing any installed copy.
  func install(_ artifact: URL, on id: DeviceID) async throws

  func uninstall(_ appID: String, on id: DeviceID) async throws

  /// Launches the app, terminating a running copy first. `environment` reaches the app process.
  func launch(
    _ appID: String, on id: DeviceID, arguments: [String], environment: [String: String]
  ) async throws

  /// Does nothing when the app isn't running.
  func terminate(_ appID: String, on id: DeviceID) async throws

  func openURL(_ url: URL, on id: DeviceID) async throws

  /// PNG of the current screen.
  func screenshot(on id: DeviceID) async throws -> Data
}
