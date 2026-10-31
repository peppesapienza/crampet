import CrampetDevice
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

struct SimctlTests {
  static let device = DeviceID("U")

  // MARK: Decoding

  @Test func decodesIOSDevicesWithTheirRuntime() throws {
    let devices = try [DeviceInfo](simctlList: Data(SimctlFixtures.devices.utf8))
    #expect(devices.count == 4)
    #expect(devices.allSatisfy { $0.osName == "iOS" })

    let booted = try #require(devices.first { $0.id == DeviceID(SimctlFixtures.bootedIPhone17) })
    #expect(booted.name == "iPhone 17")
    #expect(booted.state == .booted)
    #expect(booted.isAvailable)
    #expect(booted.osVersion == OSVersion("27.0"))
    #expect(!devices.contains { $0.name.hasPrefix("Apple Watch") })
  }

  @Test func aDevicesModelIsItsDeviceTypesName() throws {
    // Only the device's name ends its line; the device type's is followed by a comma.
    let json = SimctlFixtures.devices.replacing(
      "\"name\": \"iPhone 17 Pro\"\n", with: "\"name\": \"My phone\"\n")
    let devices = try [DeviceInfo](simctlList: Data(json.utf8))
    let renamed = try #require(devices.first { $0.name == "My phone" })
    #expect(renamed.model == "iPhone 17 Pro")
    // A type the list doesn't name keeps the device's own name as its model.
    let unknown = try #require(devices.first { $0.name == "iPhone 16" })
    #expect(unknown.model == "iPhone 16")
  }

  @Test func mapsSimctlStates() {
    #expect(DeviceInfo.State(simctl: "Booted") == .booted)
    #expect(DeviceInfo.State(simctl: "Booting") == .booting)
    #expect(DeviceInfo.State(simctl: "Shutdown") == .shutdown)
    #expect(DeviceInfo.State(simctl: "Shutting Down") == .shuttingDown)
    #expect(DeviceInfo.State(simctl: "Creating") == .unknown)
  }

  @Test(arguments: [
    ("com.apple.CoreSimulator.SimRuntime.iOS-27-0", "iOS", "27.0"),
    ("com.apple.CoreSimulator.SimRuntime.iOS-26-5", "iOS", "26.5"),
    ("com.apple.CoreSimulator.SimRuntime.watchOS-11-0", "watchOS", "11.0"),
    ("com.apple.CoreSimulator.SimRuntime.xrOS-2-0", "xrOS", "2.0"),
  ])
  func parsesRuntimeIdentifiers(identifier: String, osName: String, version: String) throws {
    let runtime = try #require(SimctlLifecycle.Runtime(identifier: identifier))
    #expect(runtime.osName == osName)
    #expect(runtime.version == OSVersion(version))
  }

  @Test func rejectsMalformedRuntimeIdentifiers() {
    #expect(SimctlLifecycle.Runtime(identifier: "com.apple.CoreSimulator.SimRuntime.iOS") == nil)
    #expect(SimctlLifecycle.Runtime(identifier: "iOS-beta") == nil)
  }

  @Test func undecodableListIsAnInternalError() async {
    let runner = FakeProcessRunner { _ in .init(stdout: "not json") }
    let error = await #expect(throws: CrampetError.self) {
      try await SimctlLifecycle(runner: runner).list()
    }
    #expect(error?.code == .internal)
  }

  // MARK: Command construction

  @Test func launchPassesArgumentsAndPrefixesTheEnvironment() async throws {
    let runner = FakeProcessRunner()
    try await SimctlLifecycle(runner: runner).launch(
      "dev.crampet.fixtures.sampleapp", on: Self.device, arguments: ["-crampetSkipLogin"],
      environment: ["CRAMPET_SEED": "42"])

    let command = try #require(runner.commands.first)
    #expect(command.executable.path == "/usr/bin/xcrun")
    #expect(
      command.arguments == [
        "simctl", "launch", "--terminate-running-process", "U",
        "dev.crampet.fixtures.sampleapp", "-crampetSkipLogin",
      ])
    #expect(command.environment == ["SIMCTL_CHILD_CRAMPET_SEED": "42"])
  }

  @Test func simpleCommands() async throws {
    let runner = FakeProcessRunner()
    let lifecycle = SimctlLifecycle(runner: runner)
    try await lifecycle.install(URL(filePath: "/tmp/My App.app"), on: Self.device)
    try await lifecycle.uninstall("com.example", on: Self.device)
    try await lifecycle.terminate("com.example", on: Self.device)
    try await lifecycle.openURL(URL(string: "sample://pay?amount=5")!, on: Self.device)
    try await lifecycle.shutdown(Self.device)

    #expect(
      runner.xcrunArguments == [
        ["simctl", "install", "U", "/tmp/My App.app"],
        ["simctl", "uninstall", "U", "com.example"],
        ["simctl", "terminate", "U", "com.example"],
        ["simctl", "openurl", "U", "sample://pay?amount=5"],
        ["simctl", "shutdown", "U"],
      ])
  }

  @Test func screenshotGoesThroughATemporaryFile() async throws {
    // simctl writes a file even when asked for `-`: the screenshot is read back from one.
    let runner = FakeProcessRunner { command in
      try Data("PNG".utf8).write(to: URL(filePath: command.arguments.last ?? ""))
      return .init()
    }
    #expect(
      try await SimctlLifecycle(runner: runner).screenshot(on: Self.device) == Data("PNG".utf8))
    let arguments = try #require(runner.xcrunArguments.first)
    #expect(Array(arguments.prefix(5)) == ["simctl", "io", "U", "screenshot", "--type=png"])
    let file = URL(filePath: try #require(arguments.last))
    #expect(file.pathExtension == "png")
    #expect(!FileManager.default.fileExists(atPath: file.path), "The temporary file is removed")
  }

  @Test func idempotentCommandsTolerateTheirNoOpErrors() async throws {
    let runner = FakeProcessRunner { command in
      switch command.arguments[1] {
      case "list":
        .init(stdout: SimctlFixtures.devices)
      case "boot":
        .init(exitCode: 149, stderr: "Unable to boot device in current state: Booted")
      case "bootstatus":
        .init()
      case "spawn":
        Self.locale(command, "en_US") ?? .init()
      case "shutdown":
        .init(exitCode: 149, stderr: "Unable to shutdown device in current state: Shutdown")
      default:
        .init(exitCode: 3, stderr: "found nothing to terminate")
      }
    }
    let lifecycle = SimctlLifecycle(runner: runner)
    // Listed as shut down, but already booted by the time `boot` runs.
    _ = try await lifecycle.boot(DeviceSpec(id: DeviceID(SimctlFixtures.iPhone17OnIOS26)))
    try await lifecycle.shutdown(Self.device)
    try await lifecycle.terminate("com.example", on: Self.device)
  }

  @Test func otherFailuresThrowProcessFailedWithSimctlsMessage() async throws {
    let runner = FakeProcessRunner { _ in
      .init(exitCode: 149, stderr: "Invalid device: NOPE")
    }
    let error = await #expect(throws: CrampetError.self) {
      try await SimctlLifecycle(runner: runner).shutdown(DeviceID("NOPE"))
    }
    #expect(error?.code == .processFailed)
    #expect(error?.message.contains("Invalid device: NOPE") == true)
    #expect(error?.message.contains("simctl shutdown NOPE") == true)
  }

  // MARK: SimctlLifecycle

  @Test func listKeepsIOSDevicesOnly() async throws {
    let lifecycle = SimctlLifecycle(runner: Self.listingRunner())
    let devices = try await lifecycle.list()
    #expect(devices.count == 4)
    #expect(devices.allSatisfy { $0.osName == "iOS" })
    #expect(devices.count(where: \.isAvailable) == 3)
  }

  @Test func availableSkipsUnavailableDevices() async throws {
    let devices = try await SimctlLifecycle(runner: Self.listingRunner()).available()
    #expect(devices.count == 3)
    #expect(devices.allSatisfy { $0.isAvailable })
  }

  @Test func noAvailableDeviceSaysHowToGetOne() async throws {
    let runner = FakeProcessRunner { _ in .init(stdout: #"{"devices":{}}"#) }
    let error = await #expect(throws: CrampetError.self) {
      try await SimctlLifecycle(runner: runner).available()
    }
    #expect(error?.code == .deviceNotFound)
    #expect(
      error?.hint
        == "Install an iOS runtime in Xcode › Settings › Components, or with `xcodebuild -downloadPlatform iOS`."
    )
  }

  @Test func bootPrefersTheBootedDeviceAndOnlyWaits() async throws {
    let runner = Self.listingRunner()
    let device = try await SimctlLifecycle(runner: runner).boot(
      DeviceSpec(model: "iPhone 17"))

    #expect(device.id == DeviceID(SimctlFixtures.bootedIPhone17))
    #expect(device.state == .booted)
    #expect(
      runner.xcrunArguments == [
        ["simctl", "list", "-j", "devicetypes", "devices"],
        ["simctl", "bootstatus", SimctlFixtures.bootedIPhone17, "-b"],
      ] + Self.localeReads(SimctlFixtures.bootedIPhone17))
  }

  @Test func bootSetsTheLocaleAndRebootsOnlyWhenItDiffers() async throws {
    let id = SimctlFixtures.bootedIPhone17
    // The device reports itself shut down from the second listing after `shutdown`.
    let listings = Mutex(0)
    let runner = FakeProcessRunner { command in
      if command.arguments.starts(with: ["simctl", "list"]) {
        let listing = listings.withLock { count in
          defer { count += 1 }
          return count
        }
        return .init(
          stdout: listing < 2
            ? SimctlFixtures.devices
            : SimctlFixtures.devices.replacing(#""state": "Booted""#, with: #""state": "Shutdown""#)
        )
      }
      return Self.locale(command, "en_AU") ?? .init()
    }
    _ = try await SimctlLifecycle(runner: runner).boot(
      DeviceSpec(model: "iPhone 17", locale: DeviceLocale(rawValue: "de-DE")!))

    let defaults = ["simctl", "spawn", id, "defaults"]
    // Waiting for the shutdown reads only the devices.
    let list = ["simctl", "list", "-j", "devices"]
    #expect(
      Array(runner.xcrunArguments.dropFirst(4)) == [
        defaults + ["write", "-g", "AppleLanguages", "-array", "de-DE"],
        defaults + ["write", "-g", "AppleLocale", "-string", "de_DE"],
        ["simctl", "shutdown", id], list, list,
        ["simctl", "boot", id],
        ["simctl", "bootstatus", id, "-b"],
      ])

    // Already in en_AU, asked for en_AU: no reboot.
    let settled = FakeProcessRunner { command in
      command.arguments.starts(with: ["simctl", "list"])
        ? .init(stdout: SimctlFixtures.devices) : Self.locale(command, "en_AU") ?? .init()
    }
    _ = try await SimctlLifecycle(runner: settled).boot(
      DeviceSpec(model: "iPhone 17", locale: DeviceLocale(rawValue: "en_AU")!))
    #expect(settled.xcrunArguments.count == 4)
  }

  @Test func preventingSystemPromptsSwitchesPasswordAutoFill() async throws {
    let runner = FakeProcessRunner()
    let lifecycle = SimctlLifecycle(runner: runner)
    try await lifecycle.prepare(Self.device, settings: DeviceSettings(preventsSystemPrompts: true))
    try await lifecycle.prepare(Self.device, settings: DeviceSettings(preventsSystemPrompts: false))
    try await lifecycle.prepare(Self.device, settings: DeviceSettings())
    let write = [
      "simctl", "spawn", "U", "defaults", "write", "com.apple.WebUI", "AutoFillPasswords",
    ]
    #expect(runner.xcrunArguments == [write + ["-bool", "NO"], write + ["-bool", "YES"]])
  }

  @Test func bootHonoursTheOSVersionAndBootsAShutDownDevice() async throws {
    let runner = Self.listingRunner()
    let device = try await SimctlLifecycle(runner: runner).boot(
      DeviceSpec(model: "iPhone 17", osVersion: OSVersion("26")))

    #expect(device.id == DeviceID(SimctlFixtures.iPhone17OnIOS26))
    #expect(device.state == .booted)
    #expect(device.osVersion.matches(OSVersion([26])))
    #expect(
      Array(runner.xcrunArguments.dropFirst()) == [
        ["simctl", "boot", SimctlFixtures.iPhone17OnIOS26],
        ["simctl", "bootstatus", SimctlFixtures.iPhone17OnIOS26, "-b"],
      ] + Self.localeReads(SimctlFixtures.iPhone17OnIOS26))
  }

  @Test func bootAnIDNoSimulatorHasIsDeviceNotFound() async throws {
    let lifecycle = SimctlLifecycle(runner: Self.listingRunner())
    let error = await #expect(throws: CrampetError.self) {
      try await lifecycle.boot(DeviceSpec(id: DeviceID("5478ACAC-F153-4E6F-B206-C5D46A505ADB")))
    }
    #expect(error?.code == .deviceNotFound)
    #expect(error?.hint?.contains("iPhone 17 (iOS 27.0)") == true)
  }

  // MARK: Creating

  @Test func bootCreatesTheModelOnTheNewestMatchingRuntime() async throws {
    let runner = Self.creatingRunner()
    let device = try await SimctlLifecycle(runner: runner).boot(DeviceSpec(model: "iPhone 18"))

    #expect(device.id == DeviceID("NEW"))
    #expect(device.name == "Crampet iPhone 18 (iOS 27.0)")
    #expect(device.model == "iPhone 18")
    #expect(device.state == .booted)
    #expect(
      Array(runner.xcrunArguments.prefix(4)) == [
        ["simctl", "list", "-j", "devicetypes", "devices"],
        ["simctl", "list", "-j", "runtimes"],
        [
          "simctl", "create", "Crampet iPhone 18 (iOS 27.0)",
          "com.apple.CoreSimulator.SimDeviceType.iPhone-18",
          "com.apple.CoreSimulator.SimRuntime.iOS-27-0",
        ],
        ["simctl", "boot", "NEW"],
      ])
  }

  @Test func bootCreatesTheModelOnTheRuntimeTheOSVersionNames() async throws {
    let runner = Self.creatingRunner()
    // iOS 27.0 runs it too, and is newer, but isn't the OS asked for.
    _ = try await SimctlLifecycle(runner: runner).boot(
      DeviceSpec(model: "iPhone Air", osVersion: OSVersion("26")))
    let create = try #require(runner.xcrunArguments.first { $0.dropFirst().first == "create" })
    #expect(create.last == "com.apple.CoreSimulator.SimRuntime.iOS-26-5")
  }

  @Test func aMissingRuntimeSaysHowToInstallIt() async throws {
    let error = await #expect(throws: CrampetError.self) {
      try await SimctlLifecycle(runner: Self.creatingRunner()).boot(
        DeviceSpec(model: "iPhone 18", osVersion: OSVersion("28")))
    }
    #expect(error?.code == .deviceNotFound)
    #expect(error?.message == "No iOS 28 simulator runtime is installed")
    #expect(error?.hint?.contains("xcodebuild -downloadPlatform iOS -buildVersion 28") == true)
  }

  @Test func aModelNoRuntimeRunsListsTheModels() async throws {
    let error = await #expect(throws: CrampetError.self) {
      try await SimctlLifecycle(runner: Self.creatingRunner()).boot(
        DeviceSpec(model: "iPhone 18", osVersion: OSVersion("26")))
    }
    #expect(error?.code == .deviceNotFound)
    #expect(error?.message == #"Xcode has no "iPhone 18" simulator for iOS 26"#)
    #expect(error?.hint == "Models: iPhone Air, iPhone 17")
  }

  @Test func deleteCreatedLeavesTheUsersSimulators() async throws {
    // Only the first is named as Crampet names the simulators it creates.
    let listing = SimctlFixtures.devices.replacing(
      "\"name\": \"iPhone 17 Pro\"\n", with: "\"name\": \"Crampet iPhone 17 Pro (iOS 27.0)\"\n"
    ).replacing(
      "\"state\": \"Booted\",\n        \"name\": \"iPhone 17\"",
      with: "\"state\": \"Booted\",\n        \"name\": \"Crampet 157\"")
    let runner = FakeProcessRunner { command in
      command.arguments.starts(with: ["simctl", "list"]) ? .init(stdout: listing) : .init()
    }
    #expect(listing.contains("Crampet 157"))
    let deleted = try await SimctlLifecycle(runner: runner).deleteCreated()

    let id = "866227F1-511D-4B77-88E5-98BC6C7F6461"
    #expect(deleted.map(\.id) == [DeviceID(id)])
    #expect(
      // Listed shut down, so it's deleted without a shutdown first.
      Array(runner.xcrunArguments.dropFirst()) == [["simctl", "delete", id]])
  }

  /// Lists the fixture devices and runtimes, creates `NEW`, and runs each device in `en_US`.
  static func creatingRunner() -> FakeProcessRunner {
    FakeProcessRunner { command in
      switch Array(command.arguments.prefix(4)) {
      case ["simctl", "list", "-j", "runtimes"]: .init(stdout: SimctlFixtures.runtimes)
      case ["simctl", "list", "-j", "devicetypes"]: .init(stdout: SimctlFixtures.devices)
      default:
        command.arguments.dropFirst().first == "create"
          ? .init(stdout: "NEW\n") : locale(command, "en_US") ?? .init()
      }
    }
  }

  /// Lists the fixture devices, each running in `en_US`.
  static func listingRunner() -> FakeProcessRunner {
    FakeProcessRunner { command in
      command.arguments.starts(with: ["simctl", "list"])
        ? .init(stdout: SimctlFixtures.devices) : locale(command, "en_US") ?? .init()
    }
  }

  /// What `defaults read` prints for the global locale settings of a device in `locale`; `nil`
  /// for any other command.
  static func locale(_ command: ProcessCommand, _ locale: String) -> FakeProcessRunner.Reply? {
    switch Array(command.arguments.suffix(2)) {
    case ["-g", "AppleLocale"]: .init(stdout: locale + "\n")
    case ["-g", "AppleLanguages"]:
      .init(stdout: "(\n    \"\(locale.replacing("_", with: "-"))\"\n)\n")
    default: nil
    }
  }

  /// The commands that read a device's locale.
  static func localeReads(_ id: String) -> [[String]] {
    ["AppleLocale", "AppleLanguages"].map {
      ["simctl", "spawn", id, "defaults", "read", "-g", $0]
    }
  }
}
