import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation

/// A run session's events folded into where the run is: what `crampet run` prints and the app's
/// Runs screen show (D51). One fold for both, so the two can't drift; it's pure, so a log gives
/// the same progress live, replayed or after a relaunch.
public struct RunProgress: Sendable, Hashable {
  /// `nil` before the first entry.
  public private(set) var state: SessionState?
  /// Why the session is `error`.
  public private(set) var error: CrampetError?
  /// The flows the run selected, in order (`runSelected`); `nil` for a log written before that
  /// event, whose selection is the flows that started.
  public private(set) var selected: [FlowID]?
  /// The flows the selection left out for the run's environment (D41).
  public private(set) var skipped: [FlowLibrary.Restriction] = []
  /// Set once the device is ready (`runStarted`): a session whose build fails has none.
  public private(set) var run: Started?
  /// The flows the run has started, in order.
  public private(set) var flows: [Flow] = []
  /// Evidence written outside any flow (the driver's log), as paths under `artifacts/`.
  public private(set) var artifacts: [String] = []
  public private(set) var log: [LogLine] = []
  /// The time of the first and, once the session is over, the terminal entry.
  public private(set) var startedAt: Date?
  public private(set) var endedAt: Date?
  /// The number of the last entry applied (0 for none): a follower resumes from the next.
  public private(set) var lastSeq = 0

  public init() {}

  public struct Started: Sendable, Hashable {
    public let id: RunID
    public let setup: Run.Setup
  }

  public struct LogLine: Sendable, Hashable {
    public let at: Date
    public let level: SessionEvent.LogLevel
    public let message: String
  }

  /// A flow of the run and how far it got. A `runFlow` step's called flow isn't a flow of its
  /// own: its steps are in `steps` of the flow that called it, with their own `flowID`.
  public struct Flow: Sendable, Hashable, Identifiable {
    public let id: FlowID
    public fileprivate(set) var steps: [Step] = []
    /// Its evidence (D30), as paths under `artifacts/`.
    public fileprivate(set) var artifacts: [String] = []
    /// `nil` while the flow runs.
    public fileprivate(set) var result: SessionEvent.FlowRecord?

    public var isRunning: Bool { result == nil }
    /// Set when the session ended with the flow unfinished: cancelled, errored or abandoned.
    public fileprivate(set) var isStopped = false
    /// Running now, which a flow stopped by the session's end isn't.
    public var isLive: Bool { isRunning && !isStopped }

    /// The intent of the last step started at `path`: paths are unique within a flow, called
    /// flows' steps included (`s2/s1`).
    public func intent(at path: StepPath) -> String? {
      steps.last { $0.path == path }?.intent
    }
  }

  public struct Step: Sendable, Hashable {
    public let path: StepPath
    /// The flow the step belongs to, which isn't the progress's when it's a called flow's.
    public let flowID: FlowID
    public let intent: String
    /// `nil` while the step runs.
    public fileprivate(set) var result: SessionEvent.StepRecord?

    public var isRunning: Bool { result == nil }
    /// Set when the session ended with the step unfinished.
    public fileprivate(set) var isStopped = false
    public var isLive: Bool { isRunning && !isStopped }
  }

  /// The flow that's running, the one a cancel or an error stops.
  public var running: Flow? {
    flows.last.flatMap { $0.isRunning ? $0 : nil }
  }

  public var results: [SessionEvent.FlowRecord] { flows.compactMap(\.result) }

  public func count(_ status: RunResult.Status) -> Int {
    flows.count { $0.result?.status == status }
  }

  /// From the first entry to the terminal one, once the session has ended.
  public var duration: Duration? {
    guard let startedAt, let endedAt else { return nil }
    return .seconds(endedAt.timeIntervalSince(startedAt))
  }

  /// The verdict so far; final once `state` is terminal.
  public var outcome: RunOutcome { RunOutcome(state: state, results: results) }

  public mutating func apply(_ entry: SessionEntry) {
    lastSeq = entry.seq
    startedAt = startedAt ?? entry.at
    switch entry.event {
    case .stateChanged(let state, let error):
      self.state = state
      self.error = error
      if state.isTerminal {
        endedAt = entry.at
        stopUnfinishedWork()
      }
    case .runSelected(let flows, let skipped):
      selected = flows
      self.skipped = skipped.map(FlowLibrary.Restriction.init)
    case .runStarted(let runID, _, let setup, _):
      run = Started(id: runID, setup: setup)
    case .runFlowStarted(let flowID):
      flows.append(Flow(id: flowID))
    case .runStepStarted(let path, let flowID, let intent):
      guard let flow = runningIndex else { return }
      flows[flow].steps.append(Step(path: path, flowID: flowID, intent: intent))
    case .runStepResult(let step):
      guard let flow = runningIndex,
        let index = flows[flow].steps.lastIndex(where: {
          $0.isRunning && $0.path == step.path && $0.flowID == step.flowID
        })
      else { return }
      flows[flow].steps[index].result = step
    case .artifactCreated(let path):
      if let flow = runningIndex {
        flows[flow].artifacts.append(path)
      } else {
        artifacts.append(path)
      }
    case .runFlowFinished(let result):
      guard let flow = runningIndex, flows[flow].id == result.flowID else { return }
      flows[flow].result = result
    case .log(let level, let message):
      log.append(LogLine(at: entry.at, level: level, message: message))
    // An authoring session's: a run's progress has none.
    case .authoringStarted, .authoringStateChanged, .planProposed, .planEdited,
      .planRevisionRequested, .planApproved, .agentStarted, .agentSaid, .agentSpent, .questionAsked,
      .questionAnswered,
      .traceAction, .traceStepMarked, .traceFinished, .explorationFinished, .recordingRejected,
      .recordingApproved, .draftReviewed, .draftSynthesized, .draftVerified, .flowSaved:
      break
    }
  }

  private mutating func stopUnfinishedWork() {
    for flow in flows.indices where flows[flow].isRunning {
      flows[flow].isStopped = true
      for step in flows[flow].steps.indices where flows[flow].steps[step].isRunning {
        flows[flow].steps[step].isStopped = true
      }
    }
  }

  private var runningIndex: Int? {
    flows.indices.last.flatMap { flows[$0].isRunning ? $0 : nil }
  }
}

extension FlowLibrary.Restriction {
  fileprivate init(_ skipped: SessionEvent.SkippedFlow) {
    self.init(
      flow: skipped.flowID, restrictedBy: skipped.restrictedBy, environments: skipped.environments)
  }
}
