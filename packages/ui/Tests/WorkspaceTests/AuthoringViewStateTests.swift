import CrampetEngine
import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetWorkspace

/// The reducer over `authored-flow`, a scripted session recorded from Engine's authoring
/// pipeline: the plan sent back once, then answered and approved; a dangerous tap allowed once;
/// the recording approved, polished by the Synthesiser pass, verified and saved. Then a few
/// events for what it doesn't show.
struct AuthoringViewStateTests {
  static let entries: [SessionEntry] = {
    (try? Engine.recordedEvents(inSession: SessionReplay.fixtureFolder("authored-flow"))) ?? []
  }()

  /// The fold through the entry that first reaches `phase`.
  func state(through phase: AuthoringViewState.Phase, occurrence: Int = 1) -> AuthoringViewState {
    var seen = 0
    var state = AuthoringViewState()
    for entry in Self.entries {
      state.apply(entry)
      if case .authoringStateChanged(phase, _) = entry.event {
        seen += 1
        if seen == occurrence { return state }
      }
    }
    Issue.record("The log never reaches \(phase) \(occurrence) times")
    return state
  }

  func state(_ events: [SessionEvent]) -> AuthoringViewState {
    AuthoringViewState(
      events.enumerated().map { offset, event in
        SessionEntry(
          seq: offset + 1, at: Date(timeIntervalSince1970: 100 + Double(offset)), event: event)
      })
  }

  @Test func theFixtureReads() {
    #expect(Self.entries.count == 54)
  }

  @Test func startsWithNothingAwaited() {
    let state = AuthoringViewState()
    #expect(state.phase == nil)
    #expect(!state.awaitsReply)
    #expect(!state.isOver)
    #expect(state.timeline.isEmpty)
  }

  @Test func thePlanWaitsForReviewWithItsQuestion() {
    let state = state(through: .awaitingPlanReview)
    #expect(state.intent == "Continue past the welcome")
    #expect(state.flowID == "authored.continue-past-the-welcome")
    #expect(state.environment == "staging")
    #expect(state.awaitsReply)
    #expect(state.plan?.intents == ["Continue past the welcome"])
    #expect(state.plan?.reusedFlows == ["app.home"])
    #expect(state.plan?.questions.map(\.answer) == [nil])
    #expect(!state.isPlanApproved)
  }

  @Test func thePlansProgressLeadsUpToItsApproval() {
    #expect(AuthoringViewState().planProgress == .drafting)
    #expect(state(through: .planning).planProgress == .drafting)
    #expect(state(through: .awaitingPlanReview).planProgress == .inReview(steps: 1))
    #expect(state(through: .planning, occurrence: 2).planProgress == .revising)
    #expect(state(through: .exploring).planProgress == nil)
  }

  @Test func aRevisedPlanReplacesTheFirst() {
    let state = state(through: .awaitingPlanReview, occurrence: 2)
    #expect(state.plan?.intents == ["Tap Continue"])
    #expect(
      state.timeline.contains { $0.item == .planRevisionRequested("Say what the step taps") })
  }

  @Test func theQuestionNamesTheDangerousLabel() {
    let state = state(through: .needsInput)
    #expect(state.isPlanApproved)
    #expect(state.plan?.questions.first?.answer == "The default one")
    #expect(state.question == .init(text: "May I tap Continue?", confirms: ["Continue"]))
    #expect(state.currentModel == "claude-sonnet-5-5")
    let refused = state.timeline.compactMap { entry in
      if case .action(let action, _) = entry.item { action } else { nil }
    }
    #expect(refused.map(\.outcome) == [.failed])
  }

  @Test func eachActionHasTheScreenItLeft() {
    let state = AuthoringViewState(Self.entries)
    #expect(state.screens == ["walk~screens/001.jpg", "walk~screens/002.jpg"])
    let screens = state.timeline.compactMap { entry in
      if case .action(_, let screen) = entry.item { screen } else { nil }
    }
    #expect(screens == ["walk~screens/001.jpg", "walk~screens/002.jpg"])
  }

  @Test func aScreenGoesWithTheLatestActionEvenAfterOtherEntries() {
    let tap = SessionEvent.TraceAction(tool: "tap", target: "#a", outcome: .changed)
    let state = state([
      .traceAction(action: tap),
      .traceAction(action: tap),
      .traceStepMarked(intent: "Tap a"),
      .artifactCreated(path: "walk~screens/001.jpg"),
      // The verification's evidence isn't a screen of the walk.
      .artifactCreated(path: "authored.a/001-s1.snapshot.json"),
    ])
    #expect(state.screens == ["walk~screens/001.jpg"])
    let screens = state.timeline.compactMap { entry in
      if case .action(_, let screen) = entry.item { screen } else { Optional<String?>.none }
    }
    #expect(screens == [nil, "walk~screens/001.jpg"])
  }

  @Test func theSynthesiserPassShowsAsADiffOfTheDeterministicDraft() throws {
    let state = state(through: .verifying)
    let review = try #require(state.review)
    #expect(review.flowFields.isEmpty)
    #expect(
      review.changes == [
        .init(
          id: "s1", kind: .changed(fields: ["intent"]), intent: "Open the app on its welcome",
          was: "Run app.home", action: "runFlow"),
        .init(
          id: "s2", kind: .changed(fields: ["intent"]), intent: "Continue past the welcome",
          was: "Tap Continue", action: "tapOn"),
        .init(
          id: "a1", kind: .added, intent: "Continue stays on screen", was: nil,
          action: "assertVisible"),
      ])
    #expect(!review.diff.isEmpty)
    // At the review's own entry, before the draft it made.
    let items = state.timeline.suffix(3).map(\.item)
    #expect(items.first == .reviewed(review, isDropped: false))
    #expect(items.dropFirst().first == .draft(attempt: 1))
  }

  @Test func aDraftAfterAFailedReviewOrAFallbackHasNoReview() {
    let base = SessionEvent.FlowText(id: "a.b", text: "crampet: 0\n")
    let failed = SessionEvent.FlowRecord(
      flowID: "a.b", status: .failed, durationMs: 10, stoppedAt: nil, error: nil, appState: nil)
    let state = state([
      .draftReviewed(deterministic: base),
      .draftSynthesized(attempt: 1, flow: .init(id: "a.b", text: "crampet: 0\nname: x\n")),
      .draftVerified(attempt: 1, run: 1, runs: 3, result: failed),
      .draftSynthesized(attempt: 2, flow: base),
    ])
    #expect(state.review == nil)
    // The pass's draft failed: its changes show as dropped.
    let reviews = state.timeline.compactMap { entry in
      if case .reviewed(_, let isDropped) = entry.item { isDropped } else { nil }
    }
    #expect(reviews == [true])
  }

  @Test func aFlowNamedLikeTheScreensFolderKeepsItsEvidenceApart() {
    let tap = SessionEvent.TraceAction(tool: "tap", target: "#a", outcome: .changed)
    let state = state([
      .traceAction(action: tap),
      // A flow whose id is `trace`, or `walk`: its evidence isn't a screen of the walk.
      .artifactCreated(path: "trace/001-s1.snapshot.json"),
      .artifactCreated(path: "walk/001-s1.snapshot.json"),
    ])
    #expect(state.screens.isEmpty)
  }

  @Test func theRecordingHoldsTheMarkedStepsAndChecks() {
    let state = state(through: .awaitingReview)
    #expect(state.question == nil)
    #expect(
      state.recording
        == .init(
          summary: "Home greets the user", steps: ["Tap Continue"],
          assertions: ["The greeting shows"]))
    #expect(
      state.timeline.contains { $0.item == .answer("Yes, go ahead", confirmed: ["Continue"]) })
  }

  @Test func theVerifiedDraftWaitsToBeSaved() throws {
    let state = state(through: .awaitingSave)
    let draft = try #require(state.draft)
    #expect(draft.id == "authored.continue-past-the-welcome")
    #expect(draft.text.contains("home.continue"))
    #expect(state.draftAttempt == 1)
    #expect(state.verification?.result.status == .passed)
    #expect(state.verification?.run == 3)
    #expect(state.saved == nil)
  }

  @Test func theWholeLogEndsSaved() {
    let state = AuthoringViewState(Self.entries)
    #expect(state.phase == .done)
    #expect(state.isOver)
    #expect(state.reachedPhase == .awaitingSave)
    #expect(
      state.saved
        == .init(
          flowID: "authored.continue-past-the-welcome",
          path: "authored/continue-past-the-welcome.flow.yaml"))
    #expect(state.agents.map(\.role) == ["operator"])
    #expect(state.agents.first?.turns == 4)
    #expect(abs(state.costUSD - 0.02) < 0.0001)
    #expect(state.lastSeq == 54)
    #expect(state.endedAt != nil)
    // A state that waits shows as its card, not a line.
    #expect(!state.timeline.contains { $0.item == .phase(.awaitingReview) })
    #expect(state.timeline.last?.item == .phase(.done))
  }

  @Test func aRejectedRecordingStartsTheStepsOver() {
    let state = state([
      .authoringStateChanged(state: .exploring, error: nil),
      .traceStepMarked(intent: "Tap the greeting"),
      .explorationFinished(summary: "Tapped the greeting", assertions: []),
      .authoringStateChanged(state: .awaitingReview, error: nil),
      .recordingRejected(feedback: "Tap Continue, not the text"),
      .authoringStateChanged(state: .exploring, error: nil),
    ])
    #expect(state.recording == nil)
    #expect(state.markedSteps.isEmpty)
    #expect(state.phase == .exploring)
  }

  @Test func aFailureKeepsWhereItStopped() {
    let error = CrampetError(code: .agentOutputInvalid, message: "No plan")
    let state = state([
      .authoringStateChanged(state: .planning, error: nil),
      .authoringStateChanged(state: .failed, error: error),
    ])
    #expect(state.phase == .failed)
    #expect(state.error == error)
    #expect(state.reachedPhase == .planning)
    #expect(state.isOver)
    #expect(!state.awaitsReply)
  }

  @Test func aNewDraftClearsTheLastVerification() {
    let flow = SessionEvent.FlowText(id: "a.b", text: "crampet: 0\n")
    let failed = SessionEvent.FlowRecord(
      flowID: "a.b", status: .failed, durationMs: 10, stoppedAt: nil, error: nil, appState: nil)
    let state = state([
      .draftSynthesized(attempt: 1, flow: flow),
      .draftVerified(attempt: 1, run: 1, runs: 3, result: failed),
      .draftSynthesized(attempt: 2, flow: flow),
    ])
    #expect(state.draftAttempt == 2)
    #expect(state.verification == nil)
  }
}
