import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation

/// What the Runs screen shows of a run session: its events folded one by one (docs/09-macos-app),
/// so the same log gives the same state live, replayed or after a relaunch.
public struct RunViewState: Equatable, Sendable {
  public var phase: SessionState = .queued
  /// Why the session is `error`.
  public var error: CrampetError?
  /// Set once the device is ready (`runStarted`): a session whose build fails has none.
  public var run: Started?
  /// The flows the run has started, in order.
  public var flows: [FlowProgress] = []
  /// Paths under the session's `artifacts/`, in the order they were written.
  public var artifacts: [String] = []
  public var log: [LogLine] = []
  /// The time of the first and, once the session is over, the last entry.
  public var startedAt: Date?
  public var endedAt: Date?
  /// The number of the last entry applied (0 for none): a follower resumes from the next.
  public var lastSeq = 0

  public init() {}

  public struct Started: Equatable, Sendable {
    public let id: RunID
    public let setup: Run.Setup
  }

  public struct LogLine: Equatable, Sendable {
    public let at: Date
    public let level: SessionEvent.LogLevel
    public let message: String
  }

  /// A flow of the run and how far it got. A `runFlow` step's called flow isn't a flow of its
  /// own: its steps are in `steps` of the flow that called it, with their own `flowID`.
  public struct FlowProgress: Equatable, Sendable, Identifiable {
    public let id: FlowID
    public var steps: [StepProgress] = []
    /// `nil` while the flow runs.
    public var result: SessionEvent.FlowRecord?

    public var isRunning: Bool { result == nil }
  }

  public struct StepProgress: Equatable, Sendable {
    public let path: StepPath
    /// The flow the step belongs to, which isn't the progress's when it's a called flow's.
    public let flowID: FlowID
    public let intent: String
    /// `nil` while the step runs.
    public var result: SessionEvent.StepRecord?

    public var isRunning: Bool { result == nil }
  }

  public var finishedFlowCount: Int { flows.count { !$0.isRunning } }
  public var passedFlowCount: Int { flows.count { $0.result?.status == .passed } }
  /// Failed or errored.
  public var failedFlowCount: Int { finishedFlowCount - passedFlowCount }

  /// The run's verdict, as `crampet run` gives it, once the session has ended.
  public var outcome: RunOutcome? {
    phase.isTerminal ? RunOutcome(state: phase, results: flows.compactMap(\.result)) : nil
  }

  /// The elapsed time of the session, once it has ended.
  public var duration: Duration? {
    guard let startedAt, let endedAt else { return nil }
    return .seconds(endedAt.timeIntervalSince(startedAt))
  }

  public mutating func apply(_ entry: SessionEntry) {
    lastSeq = entry.seq
    startedAt = startedAt ?? entry.at
    switch entry.event {
    case .stateChanged(let state, let error):
      phase = state
      self.error = error
      if state.isTerminal { endedAt = entry.at }
    case .runStarted(let runID, _, let setup, _):
      run = Started(id: runID, setup: setup)
    case .runFlowStarted(let flowID):
      flows.append(FlowProgress(id: flowID))
    case .runStepStarted(let path, let flowID, let intent):
      guard !flows.isEmpty else { return }
      flows[flows.count - 1].steps.append(
        StepProgress(path: path, flowID: flowID, intent: intent))
    case .runStepResult(let step):
      guard let flow = flows.indices.last,
        let index = flows[flow].steps.lastIndex(where: {
          $0.isRunning && $0.path == step.path && $0.flowID == step.flowID
        })
      else { return }
      flows[flow].steps[index].result = step
    case .artifactCreated(let path):
      artifacts.append(path)
    case .runFlowFinished(let result):
      guard let index = flows.lastIndex(where: { $0.id == result.flowID && $0.isRunning })
      else { return }
      flows[index].result = result
    case .log(let level, let message):
      log.append(LogLine(at: entry.at, level: level, message: message))
    }
  }
}

extension SessionEvent.FlowRecord {
  public var duration: Duration { .milliseconds(durationMs) }
}

extension SessionEvent.StepRecord {
  public var duration: Duration { .milliseconds(durationMs) }
}
