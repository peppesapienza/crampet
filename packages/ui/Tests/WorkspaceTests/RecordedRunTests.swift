import CrampetEngine
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetWorkspace

/// The reducer and the model on what Engine really logged (D61): `fixture-flows` is `crampet run`
/// of the sample app's six flows, all green, and `cancelled-run` the same run cancelled during
/// its first step. Record them again when `SessionEvent` changes (D46).
struct RecordedRunTests {
  let session = SessionID()

  func state(of name: String) async throws -> RunViewState {
    var state = RunViewState()
    for try await entry in await SessionReplay.fixture(name, as: session).events(session) {
      state.apply(entry)
    }
    return state
  }

  @Test func aPassingRunEndsCompletedWithEveryFlowPassed() async throws {
    let state = try await state(of: "fixture-flows")

    #expect(state.phase == .completed)
    #expect(state.outcome == .passed)
    #expect(state.error == nil)
    #expect(state.lastSeq == 229)
    #expect(
      state.flows.map(\.id.rawValue) == [
        "auth.otp", "auth.sign-in", "auth.sign-in-open-settings", "home.details-sheet",
        "pay.delete-card", "pay.single-use-card",
      ])
    #expect(state.flows.allSatisfy { $0.result?.status == .passed })
    #expect(state.finishedFlowCount == 6)
    #expect(state.passedFlowCount == 6)
    #expect(state.failedFlowCount == 0)
  }

  @Test func eachFlowHasItsStepsAllFinished() async throws {
    let state = try await state(of: "fixture-flows")

    #expect(state.flows.map(\.steps.count) == [11, 5, 6, 7, 26, 16])
    let steps = state.flows.flatMap(\.steps)
    #expect(steps.allSatisfy { $0.result?.status == .passed })
    #expect(steps.first?.intent == "Open the sign-in screen")
  }

  @Test func aCalledFlowsStepsAreInTheFlowThatCalledIt() async throws {
    let state = try await state(of: "fixture-flows")

    let deleteCard = try #require(state.flows.first { $0.id == "pay.delete-card" })
    #expect(
      Set(deleteCard.steps.map(\.flowID.rawValue)) == [
        "pay.delete-card", "auth.sign-in", "pay.single-use-card",
      ])
    #expect(state.flows.count { $0.id == "auth.sign-in" } == 1)
  }

  @Test func theRunKnowsWhereItRanAndWhatItWrote() async throws {
    let state = try await state(of: "fixture-flows")

    let setup = try #require(state.run?.setup)
    #expect(setup.deviceName == "Crampet run-sessions")
    #expect(setup.environment == "local")
    // The driver's log is the session's; a flow's evidence is its own (D30).
    #expect(state.artifacts == ["driver.log"])
    let otp = try #require(state.flows.first { $0.id == "auth.otp" })
    #expect(otp.artifacts.contains("auth.otp/001-s1.snapshot.json"))
    #expect(otp.artifacts.allSatisfy { $0.hasPrefix("auth.otp/") })
    #expect(state.duration == .seconds(134))
  }

  @Test func theFlowsTextsNameFlowsAndTheirSteps() async throws {
    let state = try await state(of: "fixture-flows")

    #expect(state.name(of: "auth.otp") == "Sign in with a one-time code")
    #expect(state.name(of: "nope.missing") == nil)
    let first = try #require(state.flows.first?.steps.first)
    #expect(state.definition(of: first)?.intent == first.intent)
    // A called flow's step is found in the called flow's text.
    let deleteCard = try #require(state.flows.first { $0.id == "pay.delete-card" })
    let called = try #require(deleteCard.steps.first { $0.flowID == "auth.sign-in" })
    #expect(state.definition(of: called)?.intent == called.intent)
  }

  @Test func aCancelledRunStopsWhereItWas() async throws {
    let state = try await state(of: "cancelled-run")

    #expect(state.phase == .cancelled)
    #expect(state.reachedPhase == .executing)
    #expect(state.outcome == .cancelled)
    #expect(state.error == nil)
    #expect(state.flows.map(\.id.rawValue) == ["auth.otp"])
    #expect(state.flows[0].isRunning)
    #expect(state.flows[0].steps.map(\.isRunning) == [true])
    #expect(state.finishedFlowCount == 0)
  }

  @Test func replayingInPiecesGivesTheSameState() async throws {
    let whole = try await state(of: "fixture-flows")

    var pieces = RunViewState()
    let replay = SessionReplay.fixture("fixture-flows", as: session)
    for try await entry in await replay.events(session, from: 1) where entry.seq <= 100 {
      pieces.apply(entry)
    }
    for try await entry in await replay.events(session, from: pieces.lastSeq + 1) {
      pieces.apply(entry)
    }

    #expect(pieces == whole)
  }

  @Test @MainActor func theModelFollowsTheRunToItsEnd() async throws {
    let model = RunModel(sessions: SessionReplay.fixture("fixture-flows", as: session))

    await model.follow(session)

    #expect(model.state == (try await state(of: "fixture-flows")))
    #expect(model.failure == nil)
  }
}
