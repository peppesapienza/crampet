import CrampetEngine
import CrampetExecution
import Testing

struct RunOutcomeTests {
  static func flow(_ status: RunResult.Status) -> SessionEvent.FlowRecord {
    SessionEvent.FlowRecord(
      flowID: "a", status: status, durationMs: 0, stoppedAt: nil, error: nil, appState: nil)
  }

  @Test(arguments: [
    (SessionState.completed, [RunResult.Status.passed, .passed], RunOutcome.passed),
    (.completed, [.passed, .failed], .failed),
    (.completed, [.passed, .error], .error),
    // A failure is the app's: a driver that dies in a later flow doesn't hide it.
    (.error, [.failed, .error], .failed),
    (.error, [.passed], .error),
    (.cancelled, [.failed], .cancelled),
    (.executing, [.passed], .error),
    // Its process died: the flows that finished still count.
    (.abandoned, [.passed], .error),
    (.abandoned, [.failed], .failed),
  ])
  func precedence(_ state: SessionState, _ results: [RunResult.Status], _ outcome: RunOutcome) {
    #expect(RunOutcome(state: state, results: results.map(Self.flow)) == outcome)
  }

  @Test func aSessionThatNeverReportedIsAnError() {
    #expect(RunOutcome(state: nil, results: []) == .error)
  }
}
