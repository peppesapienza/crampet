import CrampetExecution
import CrampetFlows
import CrampetPrimitives

extension RunProgress {
  /// How one flow of the run fared. `crampet run`'s summary and its JUnit report both render
  /// `verdicts`, so they can't classify a flow differently (D51).
  public enum Verdict: Sendable, Hashable {
    /// It ran to its end: passed, failed or couldn't go on, as its record says.
    case finished(Flow, SessionEvent.FlowRecord)
    /// It started and has no result: the session ended (a cancel, an error) or the log did, with
    /// it at its last step.
    case stopped(Flow)
    /// The selection left it out for the run's environment (D41).
    case skipped(FlowLibrary.Restriction)
    /// Selected, but the run didn't get to it.
    case notRun(FlowID)

    public var flowID: FlowID {
      switch self {
      case .finished(let flow, _), .stopped(let flow): flow.id
      case .skipped(let restriction): restriction.flow
      case .notRun(let id): id
      }
    }
  }

  /// A verdict for each flow the run selected, in order, then for each it skipped. A log without
  /// `runSelected` (older than it) selected the flows that started; a flow that started outside
  /// the selection, which no run writes, still gets its verdict, after the selected ones.
  public var verdicts: [Verdict] {
    let started = Dictionary(flows.map { ($0.id, $0) }) { $1 }
    let selected = self.selected ?? flows.map(\.id)
    let unselected = flows.filter { [selected = Set(selected)] in !selected.contains($0.id) }
    return selected.map { id in started[id].map(Verdict.init) ?? .notRun(id) }
      + unselected.map(Verdict.init) + skipped.map(Verdict.skipped)
  }
}

extension RunProgress.Verdict {
  fileprivate init(_ flow: RunProgress.Flow) {
    self = flow.result.map { .finished(flow, $0) } ?? .stopped(flow)
  }
}
