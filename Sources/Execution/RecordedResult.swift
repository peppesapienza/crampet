import CrampetFlows
import CrampetPrimitives
import Foundation

/// What run history keeps of one flow's run: its `RunResult` without the evidence, which stays in
/// the run session's `artifacts/` folder (D30), plus the version of every flow that ran (D23).
public struct RecordedResult: Sendable, Hashable {
  public let runID: RunID
  public let flowID: FlowID
  /// The canonical text of `flowID` that ran.
  public let version: FlowSnapshotID
  /// The versions of the flows it called with `runFlow`, at any depth.
  public let calledVersions: [FlowID: FlowSnapshotID]
  public let status: RunResult.Status
  public let duration: Duration
  public let finishedAt: Date
  /// The step it stopped at; `nil` when it passed.
  public let stoppedAt: StepPath?
  /// Why it stopped; `nil` when it passed.
  public let error: CrampetError?
  public let steps: [RecordedStep]

  public init(
    runID: RunID, flowID: FlowID, version: FlowSnapshotID,
    calledVersions: [FlowID: FlowSnapshotID], status: RunResult.Status, duration: Duration,
    finishedAt: Date, stoppedAt: StepPath?, error: CrampetError?, steps: [RecordedStep]
  ) {
    self.runID = runID
    self.flowID = flowID
    self.version = version
    self.calledVersions = calledVersions
    self.status = status
    self.duration = duration
    self.finishedAt = finishedAt
    self.stoppedAt = stoppedAt
    self.error = error
    self.steps = steps
  }
}

/// What run history keeps of one step: its `StepResult` without the snapshot and screenshot.
public struct RecordedStep: Sendable, Hashable {
  public let path: StepPath
  /// The flow the step belongs to.
  public let flowID: FlowID
  public let status: StepResult.Status
  public let duration: Duration
  public let warnings: [StepResult.Warning]
  public let error: CrampetError?

  public init(
    path: StepPath, flowID: FlowID, status: StepResult.Status, duration: Duration,
    warnings: [StepResult.Warning], error: CrampetError?
  ) {
    self.path = path
    self.flowID = flowID
    self.status = status
    self.duration = duration
    self.warnings = warnings
    self.error = error
  }
}

extension RecordedStep {
  public init(_ step: StepResult) {
    self.init(
      path: step.path, flowID: step.flowID, status: step.status, duration: step.duration,
      warnings: step.warnings, error: step.error)
  }
}

extension RunResult {
  /// Every flow that ran: this one, then the flows it called in the order they first ran.
  public var flowsThatRan: [FlowID] {
    var seen: Set<FlowID> = [flowID]
    return [flowID] + steps.map(\.flowID).filter { seen.insert($0).inserted }
  }
}
