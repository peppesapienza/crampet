import CrampetDevice
import CrampetPrimitives
import Foundation

/// An `AppRelauncher` on a device's lifecycle: launches the app again the way a run does, with the
/// same arguments and environment, after a reinstall for `clearState`.
public struct LifecycleRelauncher: AppRelauncher {
  private let lifecycle: any DeviceLifecycle
  private let device: DeviceID
  private let appID: String
  private let build: URL
  private let arguments: [String]
  private let environment: [String: String]

  /// - Parameters:
  ///   - build: What a reinstall installs: the app's `.app` bundle on iOS.
  ///   - arguments: Passed to the app on every launch.
  public init(
    lifecycle: some DeviceLifecycle, device: DeviceID, appID: String, build: URL,
    arguments: [String] = [], environment: [String: String] = [:]
  ) {
    self.lifecycle = lifecycle
    self.device = device
    self.appID = appID
    self.build = build
    self.arguments = arguments
    self.environment = environment
  }

  public func relaunch(clearState: Bool) async throws {
    if clearState { try await lifecycle.reinstall(appID, build: build, on: device) }
    try await lifecycle.launch(appID, on: device, arguments: arguments, environment: environment)
  }
}
