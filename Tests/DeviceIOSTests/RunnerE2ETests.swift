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
      let device = try await lifecycle.boot(E2E.device).id
      let product = try await E2E.driverBuild(runner: processes).build()
      let app = try await E2E.fixtureApp(runner: processes)
      try await lifecycle.install(app, on: device)
      let process = E2E.driverProcess(
        product, device: device, log: "driver-runner.log", runner: processes)
      let driver = XCUITestUIDriver(client: try await process.start())
      defer { await process.stop() }

      let runner = Runner(
        app: AppUnderTest(appID: E2E.appID, build: app), device: device,
        lifecycle: lifecycle, flows: OneFlow(flow))
      var passes = 0
      for attempt in 1...repeats {
        let session = DeviceSession(appID: E2E.appID, driver: driver)
        let result = try await runner.run(flow, on: session, variables: Self.variables)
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

    /// `inputText` without a selector types into the field that has keyboard focus (#130): the
    /// snapshot marks it `focused`.
    @Test(.timeLimit(.minutes(30)))
    func typesIntoTheFocusedField() async throws {
      let flow = try Flow(
        yaml: """
          crampet: 0
          id: auth.focused-field
          name: Type into the focused field
          intent: Tap the email field, then type without a selector
          preconditions:
            launchApp:
              clearState: true
              arguments: ["-crampetTestMode", "-crampetDisableAnimations"]
          steps:
            - id: s1
              intent: Open the sign-in screen
              tapOn:
                selector: { id: "welcome.signIn" }
            - id: s2
              intent: Focus the email field
              tapOn:
                selector: { id: "signIn.email" }
            - id: s3
              intent: Type the email into the focused field
              inputText:
                text: "ada@example.com"
            - id: s4
              intent: The email field holds it
              assertText:
                selector: { id: "signIn.email" }
                equals: "ada@example.com"
          """,
        source: "focused-field.flow.yaml")

      let processes = ProcessRunner()
      let lifecycle = SimctlLifecycle(runner: processes)
      let device = try await lifecycle.boot(E2E.device).id
      let product = try await E2E.driverBuild(runner: processes).build()
      let app = try await E2E.fixtureApp(runner: processes)
      try await lifecycle.install(app, on: device)
      let process = E2E.driverProcess(
        product, device: device, log: "driver-runner-focus.log", runner: processes)
      let driver = XCUITestUIDriver(client: try await process.start())
      defer { await process.stop() }

      let runner = Runner(
        app: AppUnderTest(appID: E2E.appID, build: app), device: device,
        lifecycle: lifecycle, flows: OneFlow(flow))
      let session = DeviceSession(appID: E2E.appID, driver: driver)
      let result = try await runner.run(flow, on: session, variables: Self.variables)
      if let divergence = result.divergence { print("  ✗ \(divergence.path): \(divergence.error)") }
      #expect(result.status == .passed)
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
