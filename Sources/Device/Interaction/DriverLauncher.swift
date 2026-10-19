import CrampetPrimitives
import Foundation

/// Builds a platform's UI driver and starts it on a device: how a session gets its `UIDriver`.
/// iOS: `XCUITestDriverLauncher` (CrampetDriver).
public protocol DriverLauncher: Sendable {
  /// Builds the driver unless it's up to date; returns what `start` launches.
  func build() async throws -> URL

  /// Starts the driver built at `driver` on `device`, writing its output to `log` with
  /// `redaction`'s secrets shown as `${secrets.NAME}` (XCTest logs what it types); returns once it
  /// answers.
  func start(_ driver: URL, on device: DeviceID, log: URL, redacting redaction: SecretRedaction)
    async throws -> any LaunchedDriver
}

/// A driver started on a device.
public protocol LaunchedDriver: Sendable {
  var ui: any UIDriver { get }

  /// Whether it exited without being asked to.
  func hasExited() async -> Bool

  /// Stops it and the processes it started, escalating to SIGKILL; returns once they've exited.
  func stop() async
}
