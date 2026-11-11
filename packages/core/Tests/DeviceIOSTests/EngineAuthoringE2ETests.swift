import CrampetDevice
import CrampetEngine
import CrampetPrimitives
import Foundation
import Testing

/// A whole authoring session on the fixture with the real `claude` (the user's own login, a few
/// cents) and a simulator: plan, explore, synthesize, verify, save, then the saved flow runs as
/// `crampet run` would. The human's side answers every prompt as a hurried reviewer would.
///
///     CRAMPET_E2E=1 swift test --filter EngineAuthoringE2ETests
///     CRAMPET_E2E=1 CRAMPET_E2E_DEVICE_ID=<udid> swift test --filter EngineAuthoringE2ETests
///
/// It works on a copy of the fixture, so the saved flow never lands in the repository.
extension E2E {
  @Suite
  struct EngineAuthoringE2ETests {
    static let device = ProcessInfo.processInfo.environment["CRAMPET_E2E_DEVICE_ID"].map {
      DeviceID($0)
    }

    @Test(.timeLimit(.minutes(30)))
    func authorsAFlowThatThenRuns() async throws {
      let root = FileManager.default.temporaryDirectory.appending(
        path: "crampet-author-e2e-\(UUID())", directoryHint: .isDirectory)
      try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
      for item in ["SampleApp", "SampleApp.xcodeproj", ".crampet"] {
        try FileManager.default.copyItem(
          at: E2E.fixture.appending(path: item), to: root.appending(path: item))
      }
      let engine = Engine(
        configuration: EngineConfiguration(
          store: E2E.output,
          environment: ProcessInfo.processInfo.environment.merging([
            "TEST_USER_EMAIL": "qa@example.com", "SECRET_TEST_USER_PASSWORD": "e2e-password",
          ]) { $1 }))
      let project = try await engine.openProject(at: root)

      let handle = try await engine.startAuthoring(
        project,
        AuthoringRequest(
          intent: "Open the account details sheet from Home, then close it",
          environment: "local", device: Self.device,
          launchArguments: ["-crampetSkipLogin", "-crampetDisableAnimations"]))
      var last: SessionEvent?
      var plan: SessionEvent.PlanRecord?
      for try await entry in await engine.events(handle.session) {
        print("▸ \(entry.seq) \(entry.event)")
        last = entry.event
        switch entry.event {
        case .planProposed(let proposed): plan = proposed
        case .authoringStateChanged(.awaitingPlanReview, _):
          let answers = Dictionary(
            uniqueKeysWithValues: (plan?.questions ?? []).map { ($0.text, "Use the defaults") })
          if let plan, plan.questions.contains(where: { $0.answer == nil }) {
            try await engine.reply(handle.session, .editPlan(plan.answering(answers)))
          } else {
            try await engine.reply(handle.session, .approvePlan)
          }
        case .planEdited(let edited):
          plan = edited
          try await engine.reply(handle.session, .approvePlan)
        case .authoringStateChanged(.needsInput, _):
          try await engine.reply(handle.session, .answer("Go ahead as you think best"))
        case .authoringStateChanged(.awaitingReview, _):
          try await engine.reply(handle.session, .approveRecording)
        case .authoringStateChanged(.awaitingSave, _):
          try await engine.reply(handle.session, .save)
        default: break
        }
      }
      #expect(last == .authoringStateChanged(state: .done, error: nil))

      let run = try await engine.startRun(
        project, RunRequest(flows: [handle.flowID], environment: "local", device: Self.device))
      var result: SessionEvent.FlowRecord?
      for try await entry in await engine.events(run.session) {
        if case .runFlowFinished(let finished) = entry.event { result = finished }
      }
      #expect(result?.status == .passed, "\(String(describing: result))")
    }
  }
}
