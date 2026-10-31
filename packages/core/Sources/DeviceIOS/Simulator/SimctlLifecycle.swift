import CrampetDevice
import CrampetPrimitives
import CrampetProcesses
import Foundation

/// `DeviceLifecycle` for iOS simulators, on `xcrun simctl` and the host's crash reports, through a
/// `ProcessRunning` so tests can replay recorded output. Failures are `PROCESS_FAILED` (with
/// simctl's message) or `TIMEOUT`.
public struct SimctlLifecycle: DeviceLifecycle {
  public let runner: any ProcessRunning
  /// Default timeout for quick commands.
  public let timeout: Duration
  /// Budget for `bootstatus -b` (a cold boot after a runtime update can take minutes).
  public let bootTimeout: Duration
  /// Where the host writes crash reports, simulator apps' included.
  public let crashReportsDirectory: URL

  public init(
    runner: some ProcessRunning = ProcessRunner(),
    timeout: Duration = .seconds(60),
    bootTimeout: Duration = .seconds(300),
    crashReportsDirectory: URL = .hostCrashReports
  ) {
    self.runner = runner
    self.timeout = timeout
    self.bootTimeout = bootTimeout
    self.crashReportsDirectory = crashReportsDirectory
  }

  /// iOS simulators only (watchOS/tvOS/visionOS ones are skipped), including unavailable ones.
  public func list() async throws -> [DeviceInfo] {
    try await list(models: true)
  }

  /// Without `models`, each device's model is its name: the device types it takes from are four
  /// times the devices' output, which polling for a state doesn't need.
  func list(models: Bool) async throws -> [DeviceInfo] {
    let sections = models ? ["devicetypes", "devices"] : ["devices"]
    return try [DeviceInfo](simctlList: try await simctl(["list", "-j"] + sections).stdout)
  }

  /// Creates the simulator a model spec needs when none matches (#199).
  public func boot(_ spec: DeviceSpec) async throws -> DeviceInfo {
    let devices = try await list()
    let device: DeviceInfo
    if let found = spec.select(from: devices) {
      device = found
    } else if let model = spec.model {
      device = try await create(model, osVersion: spec.osVersion)
    } else {
      throw CrampetError(
        code: .deviceNotFound,
        message: "No available iOS simulator matches \(spec)",
        hint: devices.availableHint
      )
    }
    if device.state != .booted {
      let output = try await simctl(["boot", device.id.rawValue], check: false)
      guard output.succeeded || output.stderrText.contains("current state: Booted") else {
        throw output.failure
      }
    }
    // Cheap when already booted; otherwise waits for SpringBoard and the data migrator.
    try await simctl(["bootstatus", device.id.rawValue, "-b"], timeout: bootTimeout)
    try await pin(spec.locale, on: device.id)
    return DeviceInfo(
      id: device.id, name: device.name, model: device.model, osName: device.osName,
      osVersion: device.osVersion,
      state: .booted, isAvailable: device.isAvailable)
  }

  /// Succeeds if the device is already shut down.
  public func shutdown(_ id: DeviceID) async throws {
    let output = try await simctl(["shutdown", id.rawValue], check: false)
    guard output.succeeded || output.stderrText.contains("current state: Shutdown") else {
      throw output.failure
    }
  }

  public func install(_ artifact: URL, on id: DeviceID) async throws {
    try await simctl(["install", id.rawValue, artifact.path], timeout: .seconds(180))
  }

  public func uninstall(_ appID: String, on id: DeviceID) async throws {
    try await simctl(["uninstall", id.rawValue, appID])
  }

  /// Relaunches the app if it's running. `environment` reaches the app through
  /// `SIMCTL_CHILD_`-prefixed variables.
  public func launch(
    _ appID: String, on id: DeviceID, arguments: [String], environment: [String: String]
  ) async throws {
    try await simctl(
      ["launch", "--terminate-running-process", id.rawValue, appID] + arguments,
      environment: Dictionary(
        uniqueKeysWithValues: environment.map { ("SIMCTL_CHILD_\($0.key)", $0.value) })
    )
  }

  /// Succeeds if the app isn't running.
  public func terminate(_ appID: String, on id: DeviceID) async throws {
    let output = try await simctl(["terminate", id.rawValue, appID], check: false)
    guard output.succeeded || output.stderrText.contains("found nothing to terminate") else {
      throw output.failure
    }
  }

  public func openURL(_ url: URL, on id: DeviceID) async throws {
    try await simctl(["openurl", id.rawValue, url.absoluteString])
  }

  /// PNG data, written by `simctl io screenshot` to stdout.
  /// Through a temporary file: given `-`, simctl writes a file named `-` in its working directory
  /// rather than to stdout (Xcode 27, checked 2026-10-12).
  public func screenshot(on id: DeviceID) async throws -> Data {
    let file = FileManager.default.temporaryDirectory
      .appending(path: "crampet-screenshot-\(UUID().uuidString).png")
    defer { try? FileManager.default.removeItem(at: file) }
    try await simctl(["io", id.rawValue, "screenshot", "--type=png", file.path])
    do {
      return try Data(contentsOf: file)
    } catch {
      try Task.checkCancellation()
      throw CrampetError(
        code: .processFailed, message: "simctl didn't write the screenshot of \(id): \(error)")
    }
  }

  // MARK: Plumbing

  @discardableResult
  func simctl(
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
}

extension URL {
  /// `~/Library/Logs/DiagnosticReports`.
  public static var hostCrashReports: URL {
    FileManager.default.homeDirectoryForCurrentUser.appending(
      path: "Library/Logs/DiagnosticReports", directoryHint: .isDirectory)
  }
}

// MARK: - simctl's vocabulary

extension [DeviceInfo] {
  /// Decodes `simctl list -j devicetypes devices`, keeping iOS devices only.
  init(simctlList json: Data) throws {
    let list = try SimctlDeviceList(simctlList: json)
    let models = Dictionary(
      (list.devicetypes ?? []).map { ($0.identifier, $0.name) }, uniquingKeysWith: { $1 })
    self = list.devices.keys.sorted().flatMap { identifier -> [DeviceInfo] in
      guard let runtime = SimctlLifecycle.Runtime(identifier: identifier), runtime.osName == "iOS"
      else {
        return []
      }
      return list.devices[identifier, default: []].map {
        DeviceInfo(
          id: DeviceID($0.udid),
          name: $0.name,
          model: $0.deviceTypeIdentifier.flatMap { models[$0] },
          osName: runtime.osName,
          osVersion: runtime.version,
          state: DeviceInfo.State(simctl: $0.state),
          isAvailable: $0.isAvailable ?? false
        )
      }
    }
  }
}

/// The output of a `simctl list -j …`.
protocol SimctlListing: Decodable {}

extension SimctlListing {
  /// A shape simctl changed is an internal error.
  init(simctlList json: Data) throws {
    do {
      self = try JSONDecoder().decode(Self.self, from: json)
    } catch {
      throw CrampetError(
        code: .internal, message: "Can't decode `simctl list -j` output: \(error)")
    }
  }
}

/// The shape of `simctl list -j devicetypes devices`.
private struct SimctlDeviceList: SimctlListing {
  struct Device: Decodable {
    let udid: String
    let name: String
    let state: String
    let isAvailable: Bool?
    let deviceTypeIdentifier: String?
  }
  /// Keyed by runtime identifier.
  let devices: [String: [Device]]
  let devicetypes: [SimctlDeviceType]?
}

/// A device type: `iPhone 17` is `com.apple.CoreSimulator.SimDeviceType.iPhone-17`.
struct SimctlDeviceType: Decodable {
  let name: String
  let identifier: String
}

extension SimctlLifecycle {
  /// A simulator runtime, from its identifier.
  struct Runtime: Hashable {
    /// e.g. `iOS`, `watchOS`, `xrOS`.
    let osName: String
    let version: OSVersion

    /// `com.apple.CoreSimulator.SimRuntime.iOS-27-0` → `iOS` 27.0; `nil` when malformed.
    init?(identifier: String) {
      guard let suffix = identifier.split(separator: ".").last else { return nil }
      let parts = suffix.split(separator: "-")
      let numbers = parts.dropFirst().compactMap { Int($0) }
      guard parts.count >= 2, numbers.count == parts.count - 1 else { return nil }
      osName = String(parts[0])
      version = OSVersion(numbers)
    }
  }
}

extension DeviceInfo.State {
  /// From simctl's state names: `Shutdown`, `Booted`, `Booting`, `Shutting Down`, …
  init(simctl state: String) {
    self =
      switch state {
      case "Booted": .booted
      case "Booting": .booting
      case "Shutdown": .shutdown
      case "Shutting Down": .shuttingDown
      default: .unknown
      }
  }
}
