import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

struct XcodeTests {
  @Test func parsesXcodebuildVersion() throws {
    let parsed = try #require(Xcode.parseVersion("Xcode 27.0\nBuild version 27A266a\n"))
    #expect(parsed.version == "27.0")
    #expect(parsed.build == "27A266a")
    #expect(Xcode.parseVersion("xcodebuild: error: tool 'xcodebuild' requires Xcode") == nil)
  }

  @Test func currentAsksXcodeSelectAndXcodebuild() async throws {
    let runner = FakeProcessRunner { command in
      command.executable.lastPathComponent == "xcode-select"
        ? .init(stdout: "/Applications/Xcode.app/Contents/Developer\n")
        : .init(stdout: "Xcode 27.0\nBuild version 27A266a\n")
    }
    let xcode = try await Xcode.current(runner: runner)

    #expect(xcode.developerDirectory.path == "/Applications/Xcode.app/Contents/Developer")
    #expect(xcode.version == "27.0")
    #expect(xcode.buildVersion == "27A266a")
    #expect(runner.commands.map(\.arguments) == [["-p"], ["xcodebuild", "-version"]])
  }

  @Test func missingXcodeIsToolchainMissing() async throws {
    let runner = FakeProcessRunner { _ in
      .init(exitCode: 2, stderr: "xcode-select: error: unable to get active developer directory")
    }
    let error = await #expect(throws: CrampetError.self) { try await Xcode.current(runner: runner) }
    #expect(error?.code == .toolchainMissing)
    #expect(error?.hint != nil)
  }

  @Test func deviceViewerPrefersDeviceHub() {
    let xcode = Xcode(
      developerDirectory: URL(filePath: "/Applications/Xcode.app/Contents/Developer"),
      version: "27.0", buildVersion: "27A266a")

    let deviceHub = "/Applications/Xcode.app/Contents/Applications/DeviceHub.app"
    let simulator = "/Applications/Xcode.app/Contents/Developer/Applications/Simulator.app"
    #expect(xcode.deviceViewerApp { _ in true }?.path == deviceHub)
    #expect(xcode.deviceViewerApp { $0.path == simulator }?.path == simulator)
    #expect(xcode.deviceViewerApp { _ in false } == nil)
  }
}
