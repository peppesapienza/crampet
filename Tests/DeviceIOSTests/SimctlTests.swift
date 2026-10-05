import CrampetDevice
import CrampetPrimitives
import Foundation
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
    await #expect { try await SimctlLifecycle(runner: runner).list() } throws: {
      ($0 as? CrampetError)?.code == .internal
    }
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
    _ = try await lifecycle.screenshot(on: Self.device)

    #expect(
      runner.xcrunArguments == [
        ["simctl", "install", "U", "/tmp/My App.app"],
        ["simctl", "uninstall", "U", "com.example"],
        ["simctl", "terminate", "U", "com.example"],
        ["simctl", "openurl", "U", "sample://pay?amount=5"],
        ["simctl", "shutdown", "U"],
        ["simctl", "io", "U", "screenshot", "--type=png", "-"],
      ])
  }

  @Test func screenshotReturnsStdout() async throws {
    let runner = FakeProcessRunner { _ in .init(stdout: "PNG") }
    #expect(
      try await SimctlLifecycle(runner: runner).screenshot(on: Self.device) == Data("PNG".utf8))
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
    #expect(devices.filter(\.isAvailable).count == 3)
  }

  @Test func bootPrefersTheBootedDeviceAndOnlyWaits() async throws {
    let runner = Self.listingRunner()
    let id = try await SimctlLifecycle(runner: runner).boot(
      DeviceSpec(name: "iPhone 17"))

    #expect(id == DeviceID(SimctlFixtures.bootedIPhone17))
    #expect(
      runner.xcrunArguments == [
        ["simctl", "list", "devices", "-j"],
        ["simctl", "bootstatus", SimctlFixtures.bootedIPhone17, "-b"],
      ])
  }

  @Test func bootHonoursTheOSVersionAndBootsAShutDownDevice() async throws {
    let runner = Self.listingRunner()
    let id = try await SimctlLifecycle(runner: runner).boot(
      DeviceSpec(name: "iPhone 17", osVersion: OSVersion("26")))

    #expect(id == DeviceID(SimctlFixtures.iPhone17OnIOS26))
    #expect(
      runner.xcrunArguments.dropFirst() == [
        ["simctl", "boot", SimctlFixtures.iPhone17OnIOS26],
        ["simctl", "bootstatus", SimctlFixtures.iPhone17OnIOS26, "-b"],
      ])
  }

  @Test func bootWithoutAMatchIsDeviceNotFound() async throws {
    let lifecycle = SimctlLifecycle(runner: Self.listingRunner())
    let error = await #expect(throws: CrampetError.self) {
      try await lifecycle.boot(DeviceSpec(name: "iPhone 16"))  // exists, but unavailable
    }
    #expect(error?.code == .deviceNotFound)
    #expect(error?.hint?.contains("iPhone 17 (iOS 27.0)") == true)
  }

  static func listingRunner() -> FakeProcessRunner {
    FakeProcessRunner { command in
      command.arguments.starts(with: ["simctl", "list"])
        ? .init(stdout: SimctlFixtures.devices) : .init()
    }
  }
}
