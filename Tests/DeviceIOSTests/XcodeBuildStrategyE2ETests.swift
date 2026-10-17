import CrampetProcesses
import Foundation
import Testing

@testable import CrampetDeviceIOS

/// Builds the fixture app with the real `xcodebuild` (no simulator needed):
///
///     CRAMPET_E2E=1 swift test --filter XcodeBuildStrategyE2ETests
@Suite(.enabled(if: e2eEnabled))
struct XcodeBuildStrategyE2ETests {
  @Test func buildingTwiceLeavesXcodeNothingToDo() async throws {
    let runner = ProcessRunner()
    let first = try await E2E.fixtureBuild(runner: runner)
    #expect(first.artifact.lastPathComponent == "SampleApp.app")

    let clock = ContinuousClock()
    let start = clock.now
    let second = try await E2E.fixtureBuild(runner: runner)
    let elapsed = clock.now - start
    #expect(second.fingerprint == first.fingerprint, "the same app")
    #expect(second.artifact != first.artifact, "a copy for each build")
    #expect(second.artifact.lastPathComponent == "SampleApp.app")
    #expect(first.artifact.exists)
    #expect(elapsed < .seconds(15), "an up-to-date build took \(elapsed)")
  }
}
