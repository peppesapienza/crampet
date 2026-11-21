import CrampetEngine
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetWorkspace

/// The feed over `authored-flow`, and the grouping rules it doesn't reach.
struct AuthoringFeedTests {
  typealias State = AuthoringViewState

  func state(_ events: [SessionEvent]) -> State {
    State(
      events.enumerated().map { offset, event in
        SessionEntry(
          seq: offset + 1, at: Date(timeIntervalSince1970: 100 + Double(offset)), event: event)
      })
  }

  @Test func theRecordedSessionReadsAsTurnsNotesAndMarkers() {
    let feed = State(AuthoringViewStateTests.entries).feed
    let shape = feed.map { item in
      switch item.kind {
      case .marker(let phase, _): "marker \(phase)"
      case .turn(let turn): "turn \(turn.role) \(turn.blocks.count)"
      case .note(let note): "note \(note)"
      case .work(let steps): "work \(steps.count)"
      }
    }
    #expect(
      shape == [
        "turn planner 1", "note planSentBack(\"Say what the step taps\")", "turn planner 1",
        "note planApproved(steps: 1, answers: [\"The default one\"])", "marker exploring",
        "turn operator 3",
        "note answered(\"Yes, go ahead\", confirmed: [\"Continue\"])", "turn operator 3",
        "note recordingApproved", "marker synthesizing", "turn synthesizer 1", "work 1",
        "marker verifying", "work 3",
        "note saved",
      ])
  }

  @Test func theSynthesiserReviewsTheDraftBeforeCrampetWritesIt() throws {
    let feed = State(AuthoringViewStateTests.entries).feed
    let index = try #require(
      feed.firstIndex {
        if case .turn(let turn) = $0.kind { turn.role == "synthesizer" } else { false }
      })
    guard case .turn(let turn) = feed[index].kind,
      case .review(let review, false) = turn.blocks.first,
      case .work(let steps) = feed[index + 1].kind
    else {
      Issue.record("No review then draft: \(feed[index...])")
      return
    }
    #expect(review.changes.count == 3)
    #expect(steps == [.draft(attempt: 1)])
    #expect(feed[index].id < feed[index + 1].id)
  }

  @Test func theSecondPlanIsARevision() {
    let revisions = State(AuthoringViewStateTests.entries).feed.compactMap { item in
      if case .turn(let turn) = item.kind, case .plan(_, let isRevision) = turn.blocks.first {
        isRevision
      } else {
        nil
      }
    }
    #expect(revisions == [false, true])
  }

  @Test func aTurnHoldsWhatTheAgentSaidItsStepsAndItsQuestion() throws {
    let feed = State(AuthoringViewStateTests.entries).feed
    guard case .turn(let turn) = try #require(feed.first { $0.id == 14 }).kind else {
      Issue.record("Entry 14 doesn't start a turn")
      return
    }
    #expect(turn.model == "claude-sonnet-5-5")
    #expect(turn.blocks.first == .text("Looking at the screen."))
    guard case .steps(let steps, _, _) = turn.blocks[1] else {
      Issue.record("The turn's second block isn't its steps")
      return
    }
    #expect(steps.count == 1)
    #expect(
      turn.blocks.last == .question(.init(text: "May I tap Continue?", confirms: ["Continue"])))
  }

  @Test func stepsInARowShareABlockUntilTheAgentSpeaks() {
    let tap = SessionEvent.TraceAction(tool: "tap", target: "#a", outcome: .changed)
    let state = state([
      .agentStarted(role: "operator", model: "m"),
      .traceAction(action: tap),
      .traceAction(action: tap),
      .agentSaid(role: "operator", text: "Now the next screen."),
      .traceAction(action: tap),
    ])
    guard case .turn(let turn) = state.feed.first?.kind else {
      Issue.record("No turn")
      return
    }
    #expect(turn.blocks.count == 3)
    if case .steps(let steps, let from, let to) = turn.blocks[0] {
      #expect(steps.count == 2)
      #expect(to.timeIntervalSince(from) == 1)
    } else {
      Issue.record("The first block isn't steps")
    }
  }

  @Test func anotherAgentEndsTheTurnAndARestartDoesNot() {
    let state = state([
      .agentStarted(role: "operator", model: "m"),
      .agentSaid(role: "operator", text: "One"),
      .agentStarted(role: "operator", model: "m"),
      .agentSaid(role: "operator", text: "Two"),
      .agentStarted(role: "synthesiser", model: "m"),
      .agentSaid(role: "synthesiser", text: "Three"),
    ])
    let roles = state.feed.compactMap { item in
      if case .turn(let turn) = item.kind { turn.role } else { nil }
    }
    #expect(roles == ["operator", "synthesiser"])
  }

  @Test func onlyTheOperatorsTurnsAreNumbered() {
    let feed = state([
      .agentStarted(role: "operator", model: "m"),
      .agentSaid(role: "operator", text: "One"),
      .agentStarted(role: "synthesiser", model: "m"),
      .agentSaid(role: "synthesiser", text: "Two"),
      .agentStarted(role: "operator", model: "m"),
      .agentSaid(role: "operator", text: "Three"),
    ]).feed
    let turns = feed.operatorTurns
    #expect(feed.compactMap { turns[$0.id] } == [1, 2])
  }

  @Test func aDividerWithNothingUnderItGivesWayAndAnEndShowsNone() {
    let state = state([
      .authoringStateChanged(state: .preparing, error: nil),
      .authoringStateChanged(state: .exploring, error: nil),
      .authoringStateChanged(state: .cancelled, error: nil),
    ])
    #expect(state.feed.map(\.kind) == [.marker(.exploring, at: Date(timeIntervalSince1970: 101))])
  }
}
