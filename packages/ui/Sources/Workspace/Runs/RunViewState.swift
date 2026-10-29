import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation

/// What the Runs screen shows of a run session: Engine's `RunProgress`, the fold `crampet run`
/// prints too, so the app and the CLI can't tell a log differently. Its members read through
/// (`state.flows`); what only the app needs is added here.
@dynamicMemberLookup
public struct RunViewState: Equatable, Sendable {
  public private(set) var progress = RunProgress()
  /// The flows the run read, called ones included, as `runStarted` gives their texts: what names
  /// a flow and its steps' actions. A text that doesn't read is left out.
  public private(set) var definitions: [FlowID: Flow] = [:]
  /// The last phase the session reached before it ended: where an error or a cancel stopped it.
  public private(set) var reachedPhase = SessionState.queued

  // Features name these through the view state: they don't import Engine (ADR-0014).
  public typealias FlowProgress = RunProgress.Flow
  public typealias StepProgress = RunProgress.Step
  public typealias LogLine = RunProgress.LogLine

  public init() {}

  public subscript<Value>(dynamicMember keyPath: KeyPath<RunProgress, Value>) -> Value {
    progress[keyPath: keyPath]
  }

  /// Queued until the first entry says otherwise.
  public var phase: SessionState { progress.state ?? .queued }

  /// The run's verdict, as `crampet run` gives it, once the session has ended.
  public var outcome: RunOutcome? { phase.isTerminal ? progress.outcome : nil }

  public var finishedFlowCount: Int { progress.flows.count { !$0.isRunning } }
  public var passedFlowCount: Int { progress.count(.passed) }
  /// Failed or errored.
  public var failedFlowCount: Int { finishedFlowCount - passedFlowCount }

  /// The flow's name, once the run has started.
  public func name(of flow: FlowID) -> String? { definitions[flow]?.name }

  /// The step as its flow file writes it; `nil` for a precondition or a flow that didn't read.
  public func definition(of step: StepProgress) -> StepRow? {
    self.step(step.path, in: step.flowID).map(StepRow.init)
  }

  /// The step at `path` of `flow`'s run as its flow file writes it, in a called flow too; `nil`
  /// for a precondition or a flow that didn't read.
  func step(at path: StepPath, of flow: FlowID) -> Step? {
    guard let progress = progress.flows.first(where: { $0.id == flow }) else { return nil }
    return step(path, in: progress.steps.last { $0.path == path }?.flowID ?? flow)
  }

  /// The step `path` ends at, in the flow file of `owner`: the flow or called flow it's in.
  private func step(_ path: StepPath, in owner: FlowID) -> Step? {
    path.ids.last.flatMap { id in definitions[owner]?.steps.first { $0.id == id } }
  }

  public mutating func apply(_ entry: SessionEntry) {
    progress.apply(entry)
    switch entry.event {
    case .stateChanged(let state, _) where !state.isTerminal:
      reachedPhase = state
    case .runStarted(_, _, _, let flows):
      for flow in flows {
        definitions[flow.id] = try? Flow(yaml: flow.text)
      }
    default:
      break
    }
  }
}

extension SessionEvent.FlowRecord {
  public var duration: Duration { .milliseconds(durationMs) }
}

extension SessionEvent.StepRecord {
  public var duration: Duration { .milliseconds(durationMs) }
}
