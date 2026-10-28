import CrampetDevice
import CrampetPrimitives

extension [DeviceInfo] {
  /// The available simulator a project pins (D49): the `model`, or by default the newest iPhone
  /// (the latest generation's base model, `iPhone 18` before `iPhone 18 Pro`), on the newest iOS
  /// it's available with. Unlike `DeviceSpec.select(from:)`, a booted one isn't preferred: a pin
  /// mustn't depend on what happens to be running.
  public func newest(model: String? = nil) -> DeviceInfo? {
    filter { device in
      device.isAvailable && (model.map { device.name == $0 } ?? device.isIPhone)
    }
    .min { $0.ranks(before: $1) }
  }

  /// The `DEVICE_NOT_FOUND` hint: the available simulators, or how to get one.
  public var availableHint: String {
    let names = Set(filter(\.isAvailable).map { "\($0.name) (\($0.osName) \($0.osVersion))" })
    guard !names.isEmpty else {
      return "Install an iOS runtime in Xcode › Settings › Components."
    }
    return "Available: " + names.sorted().joined(separator: ", ")
  }
}

extension DeviceLifecycle {
  /// The simulators that can boot, whatever their state.
  ///
  /// - Throws: `DEVICE_NOT_FOUND` when there's none, with how to get one.
  public func available() async throws -> [DeviceInfo] {
    let devices = try await list().filter(\.isAvailable)
    guard !devices.isEmpty else {
      throw CrampetError(
        code: .deviceNotFound, message: "No iOS simulator is available",
        hint: devices.availableHint)
    }
    return devices
  }
}

extension DeviceInfo {
  fileprivate var isIPhone: Bool { name.hasPrefix("iPhone") }

  /// Newer OS first, then the newer generation, then the shorter name.
  fileprivate func ranks(before other: DeviceInfo) -> Bool {
    if osVersion != other.osVersion { return osVersion > other.osVersion }
    return (-generation, name.count, name) < (-other.generation, other.name.count, other.name)
  }

  /// The number in `iPhone 17 Pro` or `iPhone 16e`; 0 for a model without one (`iPhone Air`).
  fileprivate var generation: Int {
    Int(name.dropFirst("iPhone ".count).prefix(while: \.isNumber)) ?? 0
  }
}
