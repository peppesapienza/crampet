import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetWorkspace

/// The reducer on a few events, for what the recorded log doesn't show: a failing flow, a
/// session that ends in an error, a step that no one started.
struct RunViewStateTests {
  let flow: FlowID = "auth.sign-in"
  let called: FlowID = "auth.open-menu"

  func state(_ events: [SessionEvent]) -> RunViewState {
    var state = RunViewState()
    for (offset, event) in events.enumerated() {
      state.apply(
        SessionEntry(
          seq: offset + 1, at: Date(timeIntervalSince1970: 100 + Double(offset)), event: event))
    }
    return state
  }

  func step(_ path: String, in flow: FlowID, _ status: StepResult.Status = .passed)
    -> SessionEvent.StepRecord
  {
    SessionEvent.StepRecord(
      path: StepPath(rawValue: path), flowID: flow, status: status, durationMs: 10, warnings: [],
      error: nil)
  }

  @Test func startsQueuedAndEmpty() {
    let state = RunViewState()
    #expect(state.phase == .queued)
    #expect(state.flows.isEmpty)
    #expect(state.lastSeq == 0)
    #expect(state.duration == nil)
  }

  @Test func followsTheStateMachineAndKeepsTheLastNumber() {
    let state = state([
      .stateChanged(state: .queued, error: nil),
      .stateChanged(state: .building, error: nil),
      .stateChanged(state: .executing, error: nil),
    ])
    #expect(state.phase == .executing)
    #expect(state.lastSeq == 3)
    #expect(state.endedAt == nil)
  }

  @Test func aTerminalStateEndsTheSessionAtItsTime() {
    let error = CrampetError(code: .internal, message: "The build failed")
    let state = state([
      .stateChanged(state: .queued, error: nil),
      .stateChanged(state: .error, error: error),
    ])
    #expect(state.phase == .error)
    #expect(state.error == error)
    #expect(state.duration == .seconds(1))
  }

  @Test func aStepResultFinishesTheStepItAnswers() {
    let state = state([
      .runFlowStarted(flowID: flow),
      .runStepStarted(path: StepPath(rawValue: "s1"), flowID: flow, intent: "Open the app"),
      .runStepStarted(path: StepPath(rawValue: "s2"), flowID: flow, intent: "Tap Sign in"),
      .runStepResult(step: step("s1", in: flow)),
    ])
    let steps = state.flows[0].steps
    #expect(steps.map(\.isRunning) == [false, true])
    #expect(steps[0].result?.status == .passed)
    #expect(state.flows[0].isRunning)
  }

  @Test func aCalledFlowsStepsStayWithTheFlowThatCalledIt() {
    let state = state([
      .runFlowStarted(flowID: flow),
      .runStepStarted(path: StepPath(rawValue: "s1"), flowID: flow, intent: "Open the menu"),
      .runStepStarted(path: StepPath(rawValue: "s1/s1"), flowID: called, intent: "Tap Menu"),
      .runStepResult(step: step("s1/s1", in: called)),
      .runStepResult(step: step("s1", in: flow)),
    ])
    #expect(state.flows.map(\.id) == [flow])
    #expect(state.flows[0].steps.map(\.flowID) == [flow, called])
    #expect(state.flows[0].steps.allSatisfy { !$0.isRunning })
  }

  @Test func countsFlowsByHowTheyEnded() {
    func record(_ id: FlowID, _ status: RunResult.Status) -> SessionEvent {
      .runFlowFinished(
        result: SessionEvent.FlowRecord(
          flowID: id, status: status, durationMs: 5, stoppedAt: nil, error: nil, appState: nil))
    }
    let state = state([
      .runFlowStarted(flowID: flow), record(flow, .passed),
      .runFlowStarted(flowID: called), record(called, .failed),
      .runFlowStarted(flowID: "settings.open"),
    ])
    #expect(state.finishedFlowCount == 2)
    #expect(state.passedFlowCount == 1)
    #expect(state.failedFlowCount == 1)
    #expect(state.flows.map(\.isRunning) == [false, false, true])
  }

  @Test func ignoresResultsNoStepAndNoFlowAreWaitingFor() {
    let before = state([.stateChanged(state: .executing, error: nil)])
    var after = before
    after.apply(
      SessionEntry(
        seq: 2, at: .now,
        event: .runStepStarted(path: StepPath(rawValue: "s1"), flowID: flow, intent: "")))
    after.apply(SessionEntry(seq: 3, at: .now, event: .runStepResult(step: step("s1", in: flow))))
    #expect(after.flows.isEmpty)
    #expect(after.phase == .executing)
  }

  @Test func collectsArtifactsAndLogLines() {
    let state = state([
      .artifactCreated(path: "a.png"),
      .log(level: .info, message: "Skipped `x`"),
      .artifactCreated(path: "b.png"),
    ])
    #expect(state.artifacts == ["a.png", "b.png"])
    #expect(state.log.map(\.message) == ["Skipped `x`"])
  }
}
