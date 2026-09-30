import CrampetDevice
import CrampetPrimitives
import Foundation

/// `DeviceLifecycle` for iOS simulators, on `simctl`.
public struct SimctlLifecycle: DeviceLifecycle {
  public let simctl: Simctl
  /// Budget for `bootstatus -b` (a cold boot after a runtime update can take minutes).
  public let bootTimeout: Duration

  public init(simctl: Simctl = Simctl(), bootTimeout: Duration = .seconds(300)) {
    self.simctl = simctl
    self.bootTimeout = bootTimeout
  }

  /// iOS simulators only (watchOS/tvOS/visionOS ones are skipped), including unavailable ones.
  public func list() async throws -> [DeviceInfo] {
    try await simctl.devices().compactMap { device in
      guard let runtime = device.runtime, runtime.osName == "iOS" else { return nil }
      return DeviceInfo(
        id: DeviceID(device.udid),
        name: device.name,
        osName: runtime.osName,
        osVersion: runtime.version,
        state: device.deviceState,
        isAvailable: device.isAvailable
      )
    }
  }

  public func boot(_ spec: DeviceSpec) async throws -> DeviceID {
    let devices = try await list()
    guard let device = spec.select(from: devices) else {
      throw CrampetError(
        code: .deviceNotFound,
        message: "No available iOS simulator matches \(Self.describe(spec))",
        hint: Self.availableNames(devices)
      )
    }
    if device.state != .booted {
      try await simctl.boot(device.id.rawValue)
    }
    // Cheap when already booted; otherwise waits for SpringBoard and the data migrator.
    try await simctl.waitUntilBooted(device.id.rawValue, timeout: bootTimeout)
    return device.id
  }

  public func shutdown(_ id: DeviceID) async throws {
    try await simctl.shutdown(id.rawValue)
  }

  public func install(_ artifact: URL, on id: DeviceID) async throws {
    try await simctl.install(artifact, on: id.rawValue)
  }

  public func uninstall(_ appID: String, on id: DeviceID) async throws {
    try await simctl.uninstall(appID, on: id.rawValue)
  }

  public func launch(
    _ appID: String, on id: DeviceID, arguments: [String], environment: [String: String]
  ) async throws {
    try await simctl.launch(appID, on: id.rawValue, arguments: arguments, environment: environment)
  }

  public func terminate(_ appID: String, on id: DeviceID) async throws {
    try await simctl.terminate(appID, on: id.rawValue)
  }

  public func openURL(_ url: URL, on id: DeviceID) async throws {
    try await simctl.openURL(url, on: id.rawValue)
  }

  public func screenshot(on id: DeviceID) async throws -> Data {
    try await simctl.screenshot(on: id.rawValue)
  }

  private static func describe(_ spec: DeviceSpec) -> String {
    if let id = spec.id { return "id \(id)" }
    let name = "\"\(spec.name ?? "")\""
    return spec.osVersion.map { "\(name) on iOS \($0)" } ?? name
  }

  private static func availableNames(_ devices: [DeviceInfo]) -> String {
    let names = Set(devices.filter(\.isAvailable).map { "\($0.name) (iOS \($0.osVersion))" })
    guard !names.isEmpty else {
      return "No iOS simulators are available; install a runtime in Xcode › Settings › Components."
    }
    return "Available: " + names.sorted().joined(separator: ", ")
  }
}
