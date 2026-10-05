/// Identifies one device for the adapter that owns it (a simulator UDID on iOS, an adb serial on
/// Android). Opaque to everything above the adapter.
public struct DeviceID: RawRepresentable, Hashable, Codable, Sendable, CustomStringConvertible {
  public let rawValue: String

  public init(rawValue: String) {
    self.rawValue = rawValue
  }

  public init(_ rawValue: String) {
    self.init(rawValue: rawValue)
  }

  public init(from decoder: any Decoder) throws {
    self.init(rawValue: try decoder.singleValueContainer().decode(String.self))
  }

  public func encode(to encoder: any Encoder) throws {
    var container = encoder.singleValueContainer()
    try container.encode(rawValue)
  }

  public var description: String { rawValue }
}

extension DeviceInfo {
  public enum State: String, Codable, Sendable, Hashable {
    case shutdown
    case booting
    case booted
    case shuttingDown
    case unknown
  }
}

/// A dotted OS version (`27`, `27.0`, `26.5.1`). Missing components compare as zero.
public struct OSVersion: Hashable, Codable, Sendable, Comparable, LosslessStringConvertible {
  public let components: [Int]

  public init(_ components: [Int]) {
    self.components = components
  }

  /// Parses `27.0`; `nil` for anything that isn't dot-separated non-negative integers.
  public init?(_ description: String) {
    let parts = description.split(separator: ".", omittingEmptySubsequences: false)
    let numbers = parts.compactMap { Int($0) }
    guard !parts.isEmpty, numbers.count == parts.count, numbers.allSatisfy({ $0 >= 0 }) else {
      return nil
    }
    self.init(numbers)
  }

  public init(from decoder: any Decoder) throws {
    let container = try decoder.singleValueContainer()
    let string = try container.decode(String.self)
    guard let version = OSVersion(string) else {
      throw DecodingError.dataCorruptedError(
        in: container, debugDescription: "Not an OS version: \(string)")
    }
    self = version
  }

  public func encode(to encoder: any Encoder) throws {
    var container = encoder.singleValueContainer()
    try container.encode(description)
  }

  public var description: String { components.map(String.init).joined(separator: ".") }

  /// Whether this (a device's) version satisfies a requested one, which only constrains the
  /// components it names: `27.1` satisfies `27`; `27` and `27.0.1` satisfy `27.0`; `27.1` doesn't.
  public func matches(_ requested: OSVersion) -> Bool {
    requested.components.enumerated().allSatisfy { index, value in
      (index < components.count ? components[index] : 0) == value
    }
  }

  public static func < (lhs: OSVersion, rhs: OSVersion) -> Bool {
    let count = max(lhs.components.count, rhs.components.count)
    for index in 0..<count {
      let left = index < lhs.components.count ? lhs.components[index] : 0
      let right = index < rhs.components.count ? rhs.components[index] : 0
      if left != right { return left < right }
    }
    return false
  }

  public static func == (lhs: OSVersion, rhs: OSVersion) -> Bool {
    !(lhs < rhs) && !(rhs < lhs)
  }

  public func hash(into hasher: inout Hasher) {
    var trimmed = components
    while trimmed.last == 0 { trimmed.removeLast() }
    hasher.combine(trimmed)
  }
}

public struct DeviceInfo: Hashable, Codable, Sendable {
  public let id: DeviceID
  /// Model name as the platform shows it, e.g. `iPhone 17`.
  public let name: String
  /// OS family of the runtime, e.g. `iOS`.
  public let osName: String
  public let osVersion: OSVersion
  public let state: State
  /// `false` when the device exists but can't be used (e.g. its runtime is missing).
  public let isAvailable: Bool

  public init(
    id: DeviceID,
    name: String,
    osName: String,
    osVersion: OSVersion,
    state: State,
    isAvailable: Bool = true
  ) {
    self.id = id
    self.name = name
    self.osName = osName
    self.osVersion = osVersion
    self.state = state
    self.isAvailable = isAvailable
  }
}

/// Which device a session wants: an explicit id, or a model name with an optional OS version.
public struct DeviceSpec: Hashable, Codable, Sendable, CustomStringConvertible {
  public let id: DeviceID?
  public let name: String?
  public let osVersion: OSVersion?

  /// A model name (`iPhone 17`), optionally pinned to an OS version (`27` or `27.0`).
  public init(name: String, osVersion: OSVersion? = nil) {
    self.id = nil
    self.name = name
    self.osVersion = osVersion
  }

  public init(id: DeviceID) {
    self.id = id
    self.name = nil
    self.osVersion = nil
  }

  /// For messages: `id <udid>`, `"iPhone 17"` or `"iPhone 17" on OS 26`.
  public var description: String {
    if let id { return "id \(id)" }
    let name = "\"\(name ?? "")\""
    return osVersion.map { "\(name) on OS \($0)" } ?? name
  }

  /// Picks the device to use, or `nil` when none matches.
  ///
  /// An explicit id must match exactly. Otherwise, among available devices with this name (and OS
  /// version, if given), prefer one that is already booted, then the newest OS version; ties go to
  /// the smallest id so the choice is stable.
  public func select(from devices: [DeviceInfo]) -> DeviceInfo? {
    if let id {
      return devices.first { $0.id == id && $0.isAvailable }
    }
    return
      devices
      .filter { device in
        device.isAvailable && device.name == name
          && (osVersion.map { device.osVersion.matches($0) } ?? true)
      }
      .min { lhs, rhs in
        let (lhsBooted, rhsBooted) = (lhs.state == .booted, rhs.state == .booted)
        if lhsBooted != rhsBooted { return lhsBooted }
        if lhs.osVersion != rhs.osVersion { return lhs.osVersion > rhs.osVersion }
        return lhs.id.rawValue < rhs.id.rawValue
      }
  }
}
