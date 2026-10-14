import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import CrampetSecrets
import Foundation
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

/// Every hand-written fixture flow (`fixtures/sample-ios-app/.crampet/flows`), run once by
/// `Runner` on a simulator, loaded as the project's library so `runFlow` resolves as in a real
/// run.
///
///     CRAMPET_E2E=1 swift test --filter FixtureFlowsE2ETests
///     CRAMPET_E2E=1 CRAMPET_E2E_FLOWS=pay.delete-card,auth.otp swift test --filter FixtureFlowsE2ETests
///
/// `CRAMPET_E2E_FLOWS` runs only the flows with these ids. `${secrets.*}` come from `SECRET_*`
/// (D39, D40); the fixture takes any password, so `TEST_USER_PASSWORD` has a default.
extension E2E {
  @Suite
  struct FixtureFlowsE2ETests {
    static let flows = E2E.repo.appending(
      path: "fixtures/sample-ios-app/.crampet/flows", directoryHint: .isDirectory)
    static let secrets = EnvSecretProvider(
      environment: ["SECRET_TEST_USER_PASSWORD": "e2e-password"].merging(
        ProcessInfo.processInfo.environment
      ) { $1 })

    @Test(.timeLimit(.minutes(60)))
    func runsEveryFixtureFlow() async throws {
      let library = try await FlowFiles(directory: Self.flows).library()
      let ids = ProcessInfo.processInfo.environment["CRAMPET_E2E_FLOWS"].map {
        $0.split(separator: ",").map { FlowID(rawValue: String($0)) }
      }
      // No fixture flow names an environment (D41).
      let flows = try library.selecting(ids: ids ?? [], environment: nil).flows

      let processes = ProcessRunner()
      let lifecycle = SimctlLifecycle(runner: processes)
      let device = try await lifecycle.boot(E2E.device)
      let product = try await E2E.driverBuild(runner: processes).build()
      let build = try await E2E.fixtureApp(device: device, runner: processes)
      try await lifecycle.install(build, on: device)
      let process = E2E.driverProcess(
        product, device: device, log: "driver-fixture-flows.log", runner: processes)
      let driver = XCUITestUIDriver(client: try await process.start())
      defer { await process.stop() }

      let runner = Runner(
        app: AppUnderTest(appID: E2E.appID, build: build), device: device,
        lifecycle: lifecycle, flows: library)
      let password = try await Self.secrets.secret("TEST_USER_PASSWORD")
      var passed: [FlowID] = []
      for flow in flows {
        let session = DeviceSession(appID: E2E.appID, driver: driver)
        let result = try await runner.run(flow, on: session, variables: Self.variables)
        print("▸ \(flow.id): \(result.status.rawValue) in \(result.duration)")
        for step in result.steps {
          print(
            "  \(step.path) \(step.status.rawValue) in \(step.duration)"
              + (step.warnings.isEmpty ? "" : " \(step.warnings)"))
        }
        if let divergence = result.divergence {
          print("  ✗ \(divergence.path): \(divergence.error)")
          if let snapshot = divergence.snapshot { print(snapshot.agentView()) }
        }
        #expect(result.status == .passed, "\(flow.id) didn't pass")
        if result.status == .passed { passed.append(flow.id) }
        // No drift, no interruptions, no tap that did nothing.
        #expect(result.steps.allSatisfy { $0.warnings.isEmpty }, "\(flow.id) has warnings")
        // The secure field's contents never reach the evidence.
        let shown = result.steps.compactMap(\.snapshot).flatMap(\.root.preOrder)
          .flatMap { [$0.label, $0.text, $0.value].compactMap(\.self) }
        #expect(!shown.contains { $0.contains(password) }, "\(flow.id) shows the password")
      }
      print("▸ \(passed.count)/\(flows.count) flows passed")
    }

    static let variables = Variables(
      values: ["TEST_USER_EMAIL": "qa@example.com"], runID: "e2e", timestamp: "e2e", platform: .ios,
      secret: secrets.secret)
  }
}
