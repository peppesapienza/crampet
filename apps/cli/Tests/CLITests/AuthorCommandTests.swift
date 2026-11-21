import ArgumentParser
import CrampetDevice
import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Foundation
import Synchronization
import Testing

@testable import crampet

struct AuthorCommandTests {
  // MARK: Options

  @Test
  func theIntentAloneIsADefaultRequest() throws {
    #expect(
      try AuthorCommand.parse(["Open the settings"]).request
        == AuthoringRequest(intent: "Open the settings"))
  }

  @Test
  func eachOptionMapsToTheRequest() throws {
    let command = try AuthorCommand.parse([
      "Sign in", "--env", "local", "--locale", "de-DE", "--device-id", "434520FE",
      "--launch-arg", "-crampetTestMode", "--flow-id", "auth.sign-in-2", "--model", "sonnet",
      "--model", "operator=haiku",
    ])
    #expect(
      command.request
        == AuthoringRequest(
          intent: "Sign in", environment: "local", device: DeviceID("434520FE"),
          locale: DeviceLocale(rawValue: "de_DE"), launchArguments: ["-crampetTestMode"],
          flowID: "auth.sign-in-2",
          models: [.planner: "sonnet", .operator: "haiku", .synthesizer: "sonnet"]))
  }

  @Test(arguments: [[], ["x", "--model", "healer=opus"], ["x", "--model", "operator="]])
  func rejectsMalformedArguments(_ arguments: [String]) {
    #expect(throws: (any Error).self) { _ = try AuthorCommand.parse(arguments) }
  }

  // MARK: The prompts

  /// A session as the engine would log it, with the human's replies typed at each prompt.
  @Test
  func eachStateThatWaitsIsAskedAndAnswered() async throws {
    let plan = SessionEvent.PlanRecord(
      intents: ["Tap Continue"], reusedFlows: ["auth.sign-in"],
      questions: [.init(text: "Which account?")])
    let answered = plan.answering(["Which account?": "The admin"])
    let events: [SessionEvent] = [
      .authoringStateChanged(state: .planning, error: nil),
      .planProposed(plan: plan),
      .authoringStateChanged(state: .awaitingPlanReview, error: nil),
      .planEdited(plan: answered),
      .questionAsked(question: "May I tap Delete?", confirms: ["Delete"]),
      .authoringStateChanged(state: .needsInput, error: nil),
      .traceStepMarked(intent: "Tap Continue"),
      .explorationFinished(summary: "Home shows", assertions: ["The greeting shows"]),
      .authoringStateChanged(state: .awaitingReview, error: nil),
      .draftReviewed(deterministic: .init(id: "authored.x", text: "crampet: 0\nid: y")),
      .draftSynthesized(attempt: 1, flow: .init(id: "authored.x", text: "crampet: 0\nid: x")),
      .authoringStateChanged(state: .awaitingSave, error: nil),
      .flowSaved(flowID: "authored.x", path: "authored/x.flow.yaml"),
      .authoringStateChanged(state: .done, error: nil),
    ]
    let typed = Mutex(["The admin", "", "y", "y", "Check the title too", "maybe", "y"])
    let prompts = Mutex<[String]>([])
    let replies = Mutex<[AuthoringReply]>([])
    let said = Mutex<[String]>([])
    let prompter = AuthoringPrompter(
      line: { prompt in
        prompts.withLock { $0.append(prompt) }
        return typed.withLock { $0.isEmpty ? nil : $0.removeFirst() }
      },
      reply: { reply in replies.withLock { $0.append(reply) } },
      say: { line in said.withLock { $0.append(line) } })

    let (report, failure) = await AuthorCommand.follow(
      Self.stream(events), prompting: prompter, cancel: { Issue.record("Cancelled") })

    #expect(failure == nil)
    #expect(
      replies.withLock(\.self) == [
        .editPlan(answered), .approvePlan, .allowOnce,
        .rejectRecording(feedback: "Check the title too"), .save,
      ])
    #expect(prompts.withLock { $0.first } == "Which account? ")
    // An unclear answer to saving is asked again.
    #expect(said.withLock(\.self) == ["error: Type y or n"])
    #expect(report.state == .done)
    #expect(report.exitCode == .success)
    #expect(report.saved?.path == "authored/x.flow.yaml")
  }

  @Test
  func quittingOrTheEndOfInputCancels() async throws {
    let events: [SessionEvent] = [
      .planProposed(plan: .init(intents: ["Tap Continue"])),
      .authoringStateChanged(state: .awaitingPlanReview, error: nil),
      .authoringStateChanged(state: .cancelled, error: nil),
    ]
    for typed in [["q"], []] {
      let lines = Mutex(typed)
      let cancels = Mutex(0)
      let prompter = AuthoringPrompter(
        line: { _ in lines.withLock { $0.isEmpty ? nil : $0.removeFirst() } },
        reply: { reply in Issue.record("Replied \(reply)") }, say: { _ in })
      let (report, _) = await AuthorCommand.follow(
        Self.stream(events), prompting: prompter, cancel: { cancels.withLock { $0 += 1 } })
      #expect(cancels.withLock(\.self) == 1)
      #expect(report.exitCode == ExitCode(1))
    }
  }

  @Test
  func aRefusedReplyIsReportedAndAskedAgain() async throws {
    let events: [SessionEvent] = [
      .planProposed(plan: .init(intents: ["Tap Continue"])),
      .authoringStateChanged(state: .awaitingPlanReview, error: nil),
    ]
    let attempts = Mutex(0)
    let said = Mutex<[String]>([])
    let prompter = AuthoringPrompter(
      line: { _ in "y" },
      reply: { _ in
        let attempt = attempts.withLock {
          $0 += 1
          return $0
        }
        if attempt == 1 { throw CrampetError(code: .invalidArguments, message: "Not now") }
      },
      say: { line in said.withLock { $0.append(line) } })
    _ = await AuthorCommand.follow(Self.stream(events), prompting: prompter, cancel: {})
    #expect(attempts.withLock(\.self) == 2)
    #expect(said.withLock(\.self) == ["error: Not now"])
  }

  // MARK: What it prints

  @Test
  func thePlanTheRecordingAndTheDraftPrint() {
    var report = AuthoringReport()
    let printed = [
      SessionEvent.planProposed(
        plan: .init(
          intents: ["Open Settings", "Sign out"], reusedFlows: ["auth.sign-in"],
          vars: ["EMAIL"], questions: [.init(text: "Which user?")])),
      .traceAction(action: .init(tool: "tap", target: "#settings.tab", outcome: .changed)),
      .traceAction(
        action: .init(
          tool: "tap", target: "button “Delete”", outcome: .failed,
          message: "CONFIRMATION_REQUIRED: no\nmore")),
      .traceStepMarked(intent: "Open Settings"),
      .explorationFinished(summary: "Signed out", assertions: ["Welcome shows"]),
      .draftVerified(
        attempt: 1, run: 1, runs: 2,
        result: .init(
          flowID: "x", status: .passed, durationMs: 900, stoppedAt: nil, error: nil,
          appState: nil)),
      .draftVerified(
        attempt: 1, run: 2, runs: 2,
        result: .init(
          flowID: "x", status: .failed, durationMs: 1200, stoppedAt: StepPath(["s2"]),
          error: CrampetError(code: .targetNotFound, message: "No Sign out"), appState: nil)),
    ].enumerated().flatMap { index, event in
      report.record(SessionEntry(seq: index + 1, at: .now, event: event))
    }
    #expect(
      printed == [
        "", "Plan:", "  First runs: auth.sign-in", "  1. Open Settings", "  2. Sign out",
        "  Variables: EMAIL", "  Question: Which user? — (unanswered)",
        "    tap #settings.tab", "    tap button “Delete” — refused: CONFIRMATION_REQUIRED: no",
        "  ✓ Open Settings", "", "Recording: Signed out", "  Steps marked:",
        "    - Open Settings", "  Proposed checks:", "    - Welcome shows",
        "  Run 1 of 2 passed (0.9 s).", "  Run 2 of 2 failed at s2: No Sign out",
      ])
  }

  @Test
  func theLastCleanRunMakesTheDraftGolden() {
    var report = AuthoringReport()
    let printed = (1...3).flatMap { run in
      report.record(
        SessionEntry(
          seq: run, at: .now,
          event: .draftVerified(
            attempt: 1, run: run, runs: 3,
            result: .init(
              flowID: "x", status: .passed, durationMs: 1000, stoppedAt: nil, error: nil,
              appState: nil))))
    }
    #expect(
      printed == [
        "  Run 1 of 3 passed (1.0 s).", "  Run 2 of 3 passed (1.0 s).",
        "  Run 3 of 3 passed (1.0 s).", "Golden: the draft passed 3 runs in a row.",
      ])
  }

  @Test
  func theSynthesiserPassPrintsAsADiffOfTheDeterministicDraft() {
    var report = AuthoringReport()
    let base = "crampet: 0\nid: x\nsteps:\n  - id: s1\n    intent: Tap e3\n"
    let events: [SessionEvent] = [
      .draftReviewed(deterministic: .init(id: "x", text: base)),
      .draftSynthesized(
        attempt: 1,
        flow: .init(id: "x", text: base.replacingOccurrences(of: "Tap e3", with: "Tap Next"))),
      .draftReviewed(deterministic: .init(id: "x", text: base)),
      .draftSynthesized(attempt: 1, flow: .init(id: "x", text: base)),
    ]
    let printed = events.enumerated().flatMap { index, event in
      report.record(SessionEntry(seq: index + 1, at: .now, event: event))
    }
    #expect(
      printed == [
        "", "The Synthesiser pass changed the draft:", "  --- a/x.flow.yaml",
        "  +++ b/x.flow.yaml", "  @@ -2,4 +2,4 @@", "   id: x", "   steps:", "     - id: s1",
        "  -    intent: Tap e3", "  +    intent: Tap Next",
        "The Synthesiser pass kept the draft as it was.",
      ])
  }

  static func stream(_ events: [SessionEvent]) -> AsyncThrowingStream<SessionEntry, any Error> {
    let (stream, continuation) = AsyncThrowingStream.makeStream(of: SessionEntry.self)
    for (index, event) in events.enumerated() {
      continuation.yield(SessionEntry(seq: index + 1, at: .now, event: event))
    }
    continuation.finish()
    return stream
  }
}
