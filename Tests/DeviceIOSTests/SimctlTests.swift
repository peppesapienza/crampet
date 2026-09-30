import CrampetDevice
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS

struct SimctlTests {
  // MARK: Decoding

  @Test func decodesDevicesWithTheirRuntime() throws {
    let devices = try Simctl.decodeDevices(Data(SimctlFixtures.devices.utf8))
    #expect(devices.count == 5)

    let booted = try #require(devices.first { $0.udid == SimctlFixtures.bootedIPhone17 })
    #expect(booted.name == "iPhone 17")
    #expect(booted.state == "Booted")
    #expect(booted.deviceState == .booted)
    #expect(booted.isAvailable)
    #expect(booted.deviceTypeIdentifier == "com.apple.CoreSimulator.SimDeviceType.iPhone-17")
    #expect(booted.runtime?.osName == "iOS")
    #expect(booted.runtime?.version == OSVersion("27.0"))

    let watch = try #require(devices.first { $0.name.hasPrefix("Apple Watch") })
    #expect(!watch.isAvailable)
    #expect(watch.runtime?.osName == "watchOS")
  }

  @Test func decodesRuntimes() throws {
    let runtimes = try Simctl.decodeRuntimes(Data(SimctlFixtures.runtimes.utf8))
    #expect(runtimes.map(\.version) == ["26.5", "27.0"])
    #expect(runtimes[1].buildVersion == "24A5408d")
    #expect(runtimes[1].platform == "iOS")
    #expect(runtimes[1].name == "iOS 27.0")
  }

  @Test(arguments: [
    ("com.apple.CoreSimulator.SimRuntime.iOS-27-0", "iOS", "27.0"),
    ("com.apple.CoreSimulator.SimRuntime.iOS-26-5", "iOS", "26.5"),
    ("com.apple.CoreSimulator.SimRuntime.watchOS-11-0", "watchOS", "11.0"),
    ("com.apple.CoreSimulator.SimRuntime.xrOS-2-0", "xrOS", "2.0"),
  ])
  func parsesRuntimeIdentifiers(identifier: String, osName: String, version: String) throws {
    let parsed = try #require(SimRuntime.parse(identifier: identifier))
    #expect(parsed.osName == osName)
    #expect(parsed.version == OSVersion(version))
  }

  @Test func rejectsMalformedRuntimeIdentifiers() {
    #expect(SimRuntime.parse(identifier: "com.apple.CoreSimulator.SimRuntime.iOS") == nil)
    #expect(SimRuntime.parse(identifier: "iOS-beta") == nil)
  }

  @Test func undecodableListIsAnInternalError() async {
    let runner = FakeProcessRunner { _ in .init(stdout: "not json") }
    await #expect { try await Simctl(runner: runner).devices() } throws: {
      ($0 as? CrampetError)?.code == .internal
    }
  }

  // MARK: Command construction

  @Test func launchPassesArgumentsAndPrefixesTheEnvironment() async throws {
    let runner = FakeProcessRunner { _ in .init(stdout: "dev.crampet.fixtures.sampleapp: 12345\n") }
    let pid = try await Simctl(runner: runner).launch(
      "dev.crampet.fixtures.sampleapp", on: "UDID", arguments: ["-crampetSkipLogin"],
      environment: ["CRAMPET_SEED": "42"])

    #expect(pid == 12345)
    let command = try #require(runner.commands.first)
    #expect(command.executable.path == "/usr/bin/xcrun")
    #expect(
      command.arguments == [
        "simctl", "launch", "--terminate-running-process", "UDID",
        "dev.crampet.fixtures.sampleapp", "-crampetSkipLogin",
      ])
    #expect(command.environment == ["SIMCTL_CHILD_CRAMPET_SEED": "42"])
  }

  @Test func simpleCommands() async throws {
    let runner = FakeProcessRunner()
    let simctl = Simctl(runner: runner)
    try await simctl.install(URL(filePath: "/tmp/My App.app"), on: "U")
    try await simctl.uninstall("com.example", on: "U")
    try await simctl.terminate("com.example", on: "U")
    try await simctl.openURL(URL(string: "sample://pay?amount=5")!, on: "U")
    try await simctl.shutdown("U")
    try await simctl.waitUntilBooted("U")
    _ = try await simctl.screenshot(on: "U")

    #expect(
      runner.xcrunArguments == [
        ["simctl", "install", "U", "/tmp/My App.app"],
        ["simctl", "uninstall", "U", "com.example"],
        ["simctl", "terminate", "U", "com.example"],
        ["simctl", "openurl", "U", "sample://pay?amount=5"],
        ["simctl", "shutdown", "U"],
        ["simctl", "bootstatus", "U", "-b"],
        ["simctl", "io", "U", "screenshot", "--type=png", "-"],
      ])
  }

  @Test func screenshotReturnsStdout() async throws {
    let runner = FakeProcessRunner { _ in .init(stdout: "PNG") }
    #expect(try await Simctl(runner: runner).screenshot(on: "U") == Data("PNG".utf8))
  }

  @Test func idempotentCommandsTolerateTheirNoOpErrors() async throws {
    let runner = FakeProcessRunner { command in
      switch command.arguments[1] {
      case "boot":
        .init(exitCode: 149, stderr: "Unable to boot device in current state: Booted")
      case "shutdown":
        .init(exitCode: 149, stderr: "Unable to shutdown device in current state: Shutdown")
      default:
        .init(exitCode: 3, stderr: "found nothing to terminate")
      }
    }
    let simctl = Simctl(runner: runner)
    try await simctl.boot("U")
    try await simctl.shutdown("U")
    try await simctl.terminate("com.example", on: "U")
  }

  @Test func otherFailuresThrowProcessFailedWithSimctlsMessage() async throws {
    let runner = FakeProcessRunner { _ in
      .init(exitCode: 149, stderr: "Invalid device: NOPE")
    }
    let error = await #expect(throws: CrampetError.self) {
      try await Simctl(runner: runner).boot("NOPE")
    }
    #expect(error?.code == .processFailed)
    #expect(error?.message.contains("Invalid device: NOPE") == true)
    #expect(error?.message.contains("simctl boot NOPE") == true)
  }

  // MARK: SimctlLifecycle

  @Test func listKeepsIOSDevicesOnly() async throws {
    let lifecycle = SimctlLifecycle(simctl: Simctl(runner: Self.listingRunner()))
    let devices = try await lifecycle.list()
    #expect(devices.count == 4)
    #expect(devices.allSatisfy { $0.osName == "iOS" })
    #expect(devices.filter(\.isAvailable).count == 3)
  }

  @Test func bootPrefersTheBootedDeviceAndOnlyWaits() async throws {
    let runner = Self.listingRunner()
    let id = try await SimctlLifecycle(simctl: Simctl(runner: runner)).boot(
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
    let id = try await SimctlLifecycle(simctl: Simctl(runner: runner)).boot(
      DeviceSpec(name: "iPhone 17", osVersion: OSVersion("26")))

    #expect(id == DeviceID(SimctlFixtures.iPhone17OnIOS26))
    #expect(
      runner.xcrunArguments.dropFirst() == [
        ["simctl", "boot", SimctlFixtures.iPhone17OnIOS26],
        ["simctl", "bootstatus", SimctlFixtures.iPhone17OnIOS26, "-b"],
      ])
  }

  @Test func bootWithoutAMatchIsDeviceNotFound() async throws {
    let lifecycle = SimctlLifecycle(simctl: Simctl(runner: Self.listingRunner()))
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
