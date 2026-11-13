import CrampetEngine
import CrampetWorkspace
import Foundation
import SwiftUI
import Testing

@testable import CrampetFeatures

/// What the Author screen's header, plan strip and turns say, over a few events.
struct AuthoringPresentationTests {
  typealias State = AuthoringViewState

  func state(_ events: [SessionEvent]) -> State {
    State(
      events.enumerated().map { offset, event in
        SessionEntry(
          seq: offset + 1, at: Date(timeIntervalSince1970: 100 + Double(offset)), event: event)
      })
  }

  @Test func theSpendShowsOnlyOnceThereIsOne() {
    let started = state([.agentStarted(role: "planner", model: "claude-sonnet-5-5")])
    #expect(started.contextLine == "sonnet-5-5")
    let spent = state([
      .agentStarted(role: "planner", model: "claude-sonnet-5-5"),
      .agentSpent(role: "planner", turns: 1, costUSD: 0.02),
    ])
    #expect(spent.contextLine == "sonnet-5-5 · $0.02")
    #expect(State().contextLine == nil)
  }

  @Test func theModelDropsOnlyALeadingClaude() {
    #expect("claude-sonnet-5-5".shortModel == "sonnet-5-5")
    #expect("my-claude-model".shortModel == "my-claude-model")
  }

  /// The fixture folded through the entry that first, or the `occurrence`th time, reaches `phase`.
  func fixture(through phase: State.Phase, occurrence: Int = 1) -> State {
    var seen = 0
    var state = State()
    for entry in SessionReplayFixture.entries {
      state.apply(entry)
      if case .authoringStateChanged(phase, _) = entry.event {
        seen += 1
        if seen == occurrence { return state }
      }
    }
    Issue.record("The log never reaches \(phase) \(occurrence) times")
    return state
  }

  @Test func thePlanStripSaysWhereThePlanIs() {
    #expect(State().planStatus == Text("Drafting…"))
    #expect(fixture(through: .planning).planStatus == Text("Drafting…"))
    // A Text with an argument doesn't compare equal to another built alike, so it's checked
    // for being the review's status, not its words.
    let review = fixture(through: .awaitingPlanReview).planStatus
    #expect(review != nil && review != Text("Drafting…") && review != Text("Revising…"))
    #expect(fixture(through: .planning, occurrence: 2).planStatus == Text("Revising…"))
    #expect(fixture(through: .exploring).planStatus == nil)
  }

  @Test func aQuestionNeedsAnOKOnlyWhenItConfirms() {
    #expect(fixture(through: .needsInput).statusTitle == "Needs your OK")
    let plain = state([
      .agentStarted(role: "operator", model: "m"),
      .authoringStateChanged(state: .needsInput, error: nil),
    ])
    #expect(plain.statusTitle == "Needs an answer")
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
    let numbers = feed.compactMap { feed.operatorTurns[$0.id] }
    #expect(numbers == [1, 2])
  }

  @Test func anExcerptIsTheFirstLineCut() {
    #expect("The default one".excerpt == "The default one")
    #expect("  The default one\n".excerpt == "The default one")
    #expect("First\nSecond".excerpt == "First…")
    #expect(String(repeating: "a", count: 80).excerpt == String(repeating: "a", count: 59) + "…")
  }
}

enum SessionReplayFixture {
  static let entries: [SessionEntry] =
    (try? Engine.recordedEvents(inSession: SessionReplay.fixtureFolder("authored-flow"))) ?? []
}
