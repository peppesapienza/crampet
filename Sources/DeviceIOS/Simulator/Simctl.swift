import CrampetDevice
import CrampetPrimitives
import Foundation

/// A simulator as `simctl list devices -j` reports it.
public struct SimDevice: Hashable, Sendable {
  public let udid: String
  public let name: String
  /// Raw simctl state: `Shutdown`, `Booted`, `Booting`, `Shutting Down`, …
  public let state: String
  public let isAvailable: Bool
  public let deviceTypeIdentifier: String?
  /// e.g. `com.apple.CoreSimulator.SimRuntime.iOS-27-0`.
  public let runtimeIdentifier: String

  public init(
    udid: String,
    name: String,
    state: String,
    isAvailable: Bool,
    deviceTypeIdentifier: String? = nil,
    runtimeIdentifier: String
  ) {
    self.udid = udid
    self.name = name
    self.state = state
    self.isAvailable = isAvailable
    self.deviceTypeIdentifier = deviceTypeIdentifier
    self.runtimeIdentifier = runtimeIdentifier
  }

  /// OS family and version parsed from the runtime identifier (`iOS`, `27.0`).
  public var runtime: (osName: String, version: OSVersion)? {
    SimRuntime.parse(identifier: runtimeIdentifier)
  }

  public var deviceState: DeviceState {
    switch state {
    case "Booted": .booted
    case "Booting": .booting
    case "Shutdown": .shutdown
    case "Shutting Down": .shuttingDown
    default: .unknown
    }
  }
}

/// A simulator runtime as `simctl list runtimes -j` reports it.
public struct SimRuntime: Hashable, Sendable, Decodable {
  public let identifier: String
  /// e.g. `iOS 27.0`.
  public let name: String
  public let version: String
  public let buildVersion: String
  /// e.g. `iOS`; missing from older Xcodes.
  public let platform: String?
  public let isAvailable: Bool

  private enum CodingKeys: String, CodingKey {
    case identifier, name, version, platform, isAvailable
    case buildVersion = "buildversion"
  }

  public init(
    identifier: String,
    name: String,
    version: String,
    buildVersion: String,
    platform: String?,
    isAvailable: Bool
  ) {
    self.identifier = identifier
    self.name = name
    self.version = version
    self.buildVersion = buildVersion
    self.platform = platform
    self.isAvailable = isAvailable
  }

  /// `com.apple.CoreSimulator.SimRuntime.iOS-27-0` → (`iOS`, `27.0`).
  public static func parse(identifier: String) -> (osName: String, version: OSVersion)? {
    guard let suffix = identifier.split(separator: ".").last else { return nil }
    let parts = suffix.split(separator: "-")
    let numbers = parts.dropFirst().compactMap { Int($0) }
    guard parts.count >= 2, numbers.count == parts.count - 1 else { return nil }
    return (String(parts[0]), OSVersion(numbers))
  }
}

/// Typed wrapper over `xcrun simctl`. Every call goes through a `ProcessRunning`, so tests can
/// replay recorded output. Failures are `PROCESS_FAILED` (with simctl's message) or `TIMEOUT`.
public struct Simctl: Sendable {
  public let runner: any ProcessRunning
  /// Default timeout for quick commands.
  public let timeout: Duration

  public init(runner: any ProcessRunning = ProcessRunner(), timeout: Duration = .seconds(60)) {
    self.runner = runner
    self.timeout = timeout
  }

  // MARK: Listing

  public func devices() async throws -> [SimDevice] {
    try Self.decodeDevices(try await simctl(["list", "devices", "-j"]).stdout)
  }

  public func runtimes() async throws -> [SimRuntime] {
    try Self.decodeRuntimes(try await simctl(["list", "runtimes", "-j"]).stdout)
  }

  static func decodeDevices(_ json: Data) throws -> [SimDevice] {
    struct List: Decodable {
      struct Device: Decodable {
        let udid: String
        let name: String
        let state: String
        let isAvailable: Bool?
        let deviceTypeIdentifier: String?
      }
      let devices: [String: [Device]]
    }
    let list = try decode(List.self, from: json, what: "simctl list devices")
    return list.devices.keys.sorted().flatMap { runtime in
      list.devices[runtime, default: []].map {
        SimDevice(
          udid: $0.udid,
          name: $0.name,
          state: $0.state,
          isAvailable: $0.isAvailable ?? false,
          deviceTypeIdentifier: $0.deviceTypeIdentifier,
          runtimeIdentifier: runtime
        )
      }
    }
  }

  static func decodeRuntimes(_ json: Data) throws -> [SimRuntime] {
    struct List: Decodable { let runtimes: [SimRuntime] }
    return try decode(List.self, from: json, what: "simctl list runtimes").runtimes
  }

  // MARK: Lifecycle

  /// `simctl boot`. Succeeds if the device is already booted.
  public func boot(_ udid: String) async throws {
    let output = try await simctl(["boot", udid], check: false)
    guard output.succeeded || output.stderrText.contains("current state: Booted") else {
      throw output.failure
    }
  }

  /// `simctl bootstatus -b`: waits until the device has finished booting (booting it if needed).
  public func waitUntilBooted(_ udid: String, timeout: Duration = .seconds(300)) async throws {
    try await simctl(["bootstatus", udid, "-b"], timeout: timeout)
  }

  /// `simctl shutdown`. Succeeds if the device is already shut down.
  public func shutdown(_ udid: String) async throws {
    let output = try await simctl(["shutdown", udid], check: false)
    guard output.succeeded || output.stderrText.contains("current state: Shutdown") else {
      throw output.failure
    }
  }

  public func install(_ app: URL, on udid: String, timeout: Duration = .seconds(180)) async throws {
    try await simctl(["install", udid, app.path], timeout: timeout)
  }

  public func uninstall(_ bundleID: String, on udid: String) async throws {
    try await simctl(["uninstall", udid, bundleID])
  }

  /// `simctl launch --terminate-running-process`. `environment` reaches the app through
  /// `SIMCTL_CHILD_`-prefixed variables. Returns the app's pid when simctl reports it.
  @discardableResult
  public func launch(
    _ bundleID: String,
    on udid: String,
    arguments: [String] = [],
    environment: [String: String] = [:]
  ) async throws -> Int32? {
    let output = try await simctl(
      ["launch", "--terminate-running-process", udid, bundleID] + arguments,
      environment: Dictionary(
        uniqueKeysWithValues: environment.map { ("SIMCTL_CHILD_\($0.key)", $0.value) })
    )
    // "dev.crampet.fixtures.sampleapp: 12345"
    return output.stdoutText.split(separator: ":").last.flatMap {
      Int32($0.trimmingCharacters(in: .whitespacesAndNewlines))
    }
  }

  /// `simctl terminate`. Succeeds if the app isn't running.
  public func terminate(_ bundleID: String, on udid: String) async throws {
    let output = try await simctl(["terminate", udid, bundleID], check: false)
    guard output.succeeded || output.stderrText.contains("found nothing to terminate") else {
      throw output.failure
    }
  }

  public func openURL(_ url: URL, on udid: String) async throws {
    try await simctl(["openurl", udid, url.absoluteString])
  }

  /// `simctl io screenshot` to stdout; PNG data.
  public func screenshot(on udid: String) async throws -> Data {
    try await simctl(["io", udid, "screenshot", "--type=png", "-"]).stdout
  }

  // MARK: Plumbing

  @discardableResult
  private func simctl(
    _ arguments: [String],
    environment: [String: String] = [:],
    timeout: Duration? = nil,
    check: Bool = true
  ) async throws -> ProcessOutput {
    try await runner.run(
      .xcrun(["simctl"] + arguments, environment: environment),
      timeout: timeout ?? self.timeout,
      check: check
    )
  }

  private static func decode<T: Decodable>(_ type: T.Type, from json: Data, what: String) throws
    -> T
  {
    do {
      return try JSONDecoder().decode(type, from: json)
    } catch {
      throw CrampetError(
        code: .internal, message: "Can't decode `\(what) -j` output: \(error)")
    }
  }
}
