import CrampetPrimitives
import Foundation

/// Device lifecycle outside the app's UI: find, boot, prepare, install, launch, permissions, and
/// the evidence a run collects (screenshots, video, logs, crash reports). iOS: `SimctlLifecycle`.
///
/// Errors are `CrampetError`s. App ids are platform app identifiers (a bundle id on iOS).
public protocol DeviceLifecycle: Sendable {
  associatedtype Recording: DeviceRecording

  func list() async throws -> [DeviceInfo]

  /// Selects a device for `spec` (see `DeviceSpec.select(from:)`), creating one of its model when
  /// none matches, boots it unless it already is, sets its locale to `spec.locale` (rebooting
  /// when that changes it), and returns it, booted, once it has finished booting. Throws
  /// `DEVICE_NOT_FOUND` when nothing matches and the platform can't create the model.
  func boot(_ spec: DeviceSpec) async throws -> DeviceInfo

  /// Deletes the devices `boot(_:)` created and returns them.
  func deleteCreated() async throws -> [DeviceInfo]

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

  /// Applies appearance and status bar; `nil` settings are left as they are.
  func prepare(_ id: DeviceID, settings: DeviceSettings) async throws

  /// Sets a permission without a prompt. Some changes terminate the app if it's running. Throws
  /// `UNSUPPORTED` for a permission the platform can't set this way.
  func setPermission(
    _ permission: Permission, _ state: Permission.State, appID: String, on id: DeviceID
  ) async throws

  /// Starts recording the screen to `file` (replacing it); returns once recording has started.
  func startVideo(on id: DeviceID, to file: URL) async throws -> Recording

  /// The app's log lines since `since`, oldest first, including those from the platform's
  /// frameworks in its process (`LogLine.isSystem`).
  func appLogs(appID: String, on id: DeviceID, since: Date) async throws -> [LogLine]

  /// Crash reports of the app on this device since `since`, oldest first. The platform writes
  /// a report a few seconds after the crash: a caller that just saw the app die wants
  /// `crashReport(appID:on:since:)`, which waits for it.
  func crashReports(appID: String, on id: DeviceID, since: Date) async throws -> [CrashReport]

  /// The app's latest crash report since `since`, waiting as long as the platform takes to write
  /// one; `nil` when none arrives.
  func crashReport(appID: String, on id: DeviceID, since: Date) async throws -> CrashReport?
}

extension DeviceLifecycle {
  /// Uninstalls and installs the app again: its data, settings and permissions start fresh.
  public func reinstall(_ appID: String, build: URL, on id: DeviceID) async throws {
    try await uninstall(appID, on: id)
    try await install(build, on: id)
  }
}
