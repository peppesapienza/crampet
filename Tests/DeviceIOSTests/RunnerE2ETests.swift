import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

/// The fixture's hand-written flow, run by `Runner` on a simulator through the real adapters:
/// `clearState` reinstalls under a live driver, a secret goes into a real secure field, steps
/// settle on real screens.
///
///     CRAMPET_E2E=1 swift test --filter RunnerE2ETests
///     CRAMPET_E2E=1 CRAMPET_E2E_REPEAT=20 swift test --filter RunnerE2ETests
///
/// `CRAMPET_E2E_REPEAT` runs the flow that many times in a row (default 1), all of which must pass.
extension E2E {
  @Suite
  struct RunnerE2ETests {
    static let flowFile = E2E.repo.appending(
      path: "fixtures/sample-ios-app/.crampet/flows/auth/sign-in-open-settings.flow.yaml")
    static let password = "e2e-password"

    @Test(.timeLimit(.minutes(60)))
    func runsTheFixtureFlow() async throws {
      let repeats = ProcessInfo.processInfo.environment["CRAMPET_E2E_REPEAT"].flatMap(Int.init) ?? 1
      let flow = try Flow(
        yaml: try String(contentsOf: Self.flowFile, encoding: .utf8),
        source: Self.flowFile.lastPathComponent)

      let processes = ProcessRunner()
      let lifecycle = SimctlLifecycle(runner: processes)
      let device = try await lifecycle.boot(E2E.device)
      let product = try await DriverBuild(
        sourceRoot: E2E.repo, cacheRoot: E2E.output.appending(path: "drivers"), runner: processes
      ).build()
      let build = try await E2E.fixtureApp(device: device, runner: processes)
      try await lifecycle.install(build, on: device)
      let process = DriverProcess(
        xctestrun: product.xctestrun, device: device,
        log: E2E.output.appending(path: "driver-runner.log"), runner: processes)
      let driver = XCUITestUIDriver(client: try await process.start())
      defer { await process.stop() }

      let runner = Runner(
        app: AppUnderTest(appID: E2E.appID, build: build), device: device,
        lifecycle: lifecycle, driver: driver, flows: OneFlow(flow))
      var passes = 0
      for attempt in 1...repeats {
        let outcome = try await runner.run(flow, variables: Self.variables)
        let result = outcome.result
        let steps = result.steps.map {
          "\($0.path) \($0.status.rawValue) in \($0.duration)"
            + ($0.warnings.isEmpty ? "" : " \($0.warnings)")
        }
        print("▸ Run \(attempt)/\(repeats): \(result.status.rawValue) in \(result.duration)")
        print("  " + steps.joined(separator: "\n  "))
        if let divergence = result.divergence {
          print("  ✗ \(divergence.path): \(divergence.error)")
          if let snapshot = divergence.snapshot { print(snapshot.agentView()) }
        }
        #expect(result.status == .passed, "Run \(attempt) didn't pass")
        if result.status == .passed { passes += 1 }
        // System prompts are prevented (D28): no "Save Password?" sheet to answer.
        #expect(result.steps.allSatisfy { $0.warnings.isEmpty })
        let password = result.steps.first { $0.path.description == "s3" }?.snapshot?.root.preOrder
          .first { $0.identifier == "signIn.password" }
        #expect(password?.value?.contains(Self.password) != true)
      }
      print("▸ \(passes)/\(repeats) passed")

      // Divergence evidence: a real PNG, and no file left behind in the working directory.
      let png = try await lifecycle.screenshot(on: device)
      #expect(png.starts(with: [0x89, 0x50, 0x4E, 0x47]))
      #expect(!FileManager.default.fileExists(atPath: "-"))
    }

    static let variables = Variables(
      values: ["TEST_USER_EMAIL": "qa@example.com"], runID: "e2e", timestamp: "e2e", platform: .ios
    ) { name in
      guard name == "TEST_USER_PASSWORD" else {
        throw CrampetError(code: .secretNotFound, message: "No secret \(name)")
      }
      return password
    }
  }
}

/// The flow under test; it calls no others.
private struct OneFlow: FlowSource {
  let flow: Flow

  init(_ flow: Flow) {
    self.flow = flow
  }

  func flow(_ id: FlowID) async throws -> Flow {
    guard id == flow.id else {
      throw CrampetError(code: .flowInvalid, message: "No flow \(id)")
    }
    return flow
  }
}
