import CrampetDevice
import CrampetProcesses
import Foundation
import Testing

@testable import CrampetDeviceIOS

/// Settings shared by the simulator (E2E) suites.
///
///     CRAMPET_E2E=1 swift test --filter DeviceIOSE2ETests
///     CRAMPET_E2E=1 CRAMPET_E2E_DEVICE_ID=<udid> swift test --filter UIDriverE2ETests
///
/// One simulator runs one XCUITest session at a time. So every simulator suite is nested in this
/// serialized suite (`extension E2E { @Suite struct … }`): Swift Testing runs suites in parallel,
/// and `.serialized` on a suite only orders its own tests. Parallel runs (two worktrees, two
/// agents) each pass their own simulator with `CRAMPET_E2E_DEVICE_ID`.
@Suite(.serialized, .enabled(if: ProcessInfo.processInfo.environment["CRAMPET_E2E"] == "1"))
enum E2E {
  /// The simulator: `CRAMPET_E2E_DEVICE_ID` (a UDID) if set, else an "iPhone 17".
  static let device =
    ProcessInfo.processInfo.environment["CRAMPET_E2E_DEVICE_ID"].map {
      DeviceSpec(id: DeviceID($0))
    }
    ?? DeviceSpec(name: "iPhone 17")

  static let repo = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent()
  static let output = repo.appending(path: ".build/e2e", directoryHint: .isDirectory)
  static let appID = "dev.crampet.fixtures.sampleapp"

  /// An incremental `xcodebuild build` of the fixture app (quick when nothing changed).
  static func fixtureApp(device: DeviceID, runner: ProcessRunner) async throws -> URL {
    let derivedData = output.appending(path: "dd-fixture")
    _ = try await runner.run(
      .xcrun([
        "xcodebuild", "build", "-quiet",
        "-project", repo.appending(path: "fixtures/sample-ios-app/SampleApp.xcodeproj").path,
        "-scheme", "SampleApp",
        "-destination", "id=\(device.rawValue)",
        "-derivedDataPath", derivedData.path,
      ]),
      timeout: .seconds(900))
    return derivedData.appending(path: "Build/Products/Debug-iphonesimulator/SampleApp.app")
  }
}
