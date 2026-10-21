/// What a `UIDriver` reports when it answers `health`.
public struct UIDriverHealth: Codable, Sendable, Hashable {
  public let driverVersion: String
  /// The device's OS version as the driver reads it, e.g. `27.0`.
  public let osVersion: String
  /// The device's name as the driver reads it, e.g. `iPhone 17`.
  public let deviceName: String
  /// Time since the driver started; shorter than before means it restarted.
  public let uptime: Duration

  public init(driverVersion: String, osVersion: String, deviceName: String, uptime: Duration) {
    self.driverVersion = driverVersion
    self.osVersion = osVersion
    self.deviceName = deviceName
    self.uptime = uptime
  }
}
