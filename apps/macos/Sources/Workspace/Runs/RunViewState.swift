import CrampetEngine
import Foundation

/// What the Runs screen shows of a run session: Engine's `RunProgress`, the fold `crampet run`
/// prints too, so the app and the CLI can't tell a log differently. Its members read through
/// (`state.flows`); what only the app needs is added here.
@dynamicMemberLookup
public struct RunViewState: Equatable, Sendable {
  public private(set) var progress = RunProgress()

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

  public mutating func apply(_ entry: SessionEntry) {
    progress.apply(entry)
  }
}

extension SessionEvent.FlowRecord {
  public var duration: Duration { .milliseconds(durationMs) }
}

extension SessionEvent.StepRecord {
  public var duration: Duration { .milliseconds(durationMs) }
}
