import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation

/// Where a step is in a run: its id, after the ids of the `runFlow` steps that called its flow
/// (`s1/s3` is step `s3` of the flow that step `s1` called). Empty for the top-level flow's
/// preconditions.
public struct StepPath: Hashable, Sendable, Codable, CustomStringConvertible {
  public let ids: [Step.ID]

  public init(_ ids: [Step.ID]) {
    self.ids = ids
  }

  public static let preconditions = StepPath([])

  func appending(_ id: Step.ID) -> StepPath { StepPath(ids + [id]) }

  /// `s1/s3`, or `preconditions`.
  public var description: String {
    ids.isEmpty ? "preconditions" : ids.map(\.rawValue).joined(separator: "/")
  }
}

/// What one step did. A `runFlow` step's result follows those of the called flow's steps.
public struct StepResult: Sendable, Hashable, Codable {
  public enum Status: String, Sendable, Codable {
    case passed
    case failed
    /// An `optional` step whose element didn't show in time.
    case skipped
  }

  /// Something worth knowing about a step that passed.
  public enum Warning: Sendable, Hashable, Codable {
    /// The selector didn't match but this fallback did: an early sign of drift.
    case selectorDrift(fallback: Int)
    /// The step acted, but nothing visible changed.
    case noEffect
    /// A known OS prompt showed while the step waited, and this button answered it (D15).
    case interruption(DeviceAlert, pressed: String)
  }

  public let path: StepPath
  /// The flow the step belongs to.
  public let flowID: FlowID
  public let status: Status
  public let duration: Duration
  public let warnings: [Warning]
  /// Why it failed or was skipped.
  public let error: CrampetError?
  /// The screen after the step (D26); `nil` for a `runFlow` step, whose steps have their own.
  public let snapshot: Snapshot?
  /// PNG of the screen after the step, when the run takes one every step (D26).
  public let screenshot: Data?
}

/// One flow's run on one device: its steps and, when it didn't pass, where and why.
public struct RunResult: Sendable, Hashable, Codable {
  public enum Status: String, Sendable, Codable {
    case passed
    /// A step found the app not as the flow expects: the app or the flow may be wrong.
    case failed
    /// The run couldn't go on (the device, the driver, the launch): says nothing about the app.
    case error
  }

  public let flowID: FlowID
  public let status: Status
  public let duration: Duration
  public let steps: [StepResult]
  /// Where the run stopped; `nil` when it passed.
  public let divergence: Divergence?
}

/// The step a run stopped at, with the evidence triage and healing start from
/// (docs/07-healing.md, Pipeline).
public struct Divergence: Sendable, Hashable, Codable {
  public let path: StepPath
  /// The flow the step belongs to.
  public let flowID: FlowID
  /// What the step is for; the flow's intent for a failure in its preconditions.
  public let intent: String
  public let error: CrampetError
  /// The screen it stopped on, when one could be taken.
  public let snapshot: Snapshot?
  /// PNG of that screen, when one could be taken.
  public let screenshot: Data?
  /// The app's state when the run stopped, when the driver could tell.
  public let appState: AppState?
  /// The app's crash report, when it wasn't running and one was written.
  public let crash: CrashReport?
}

/// What a run reports as it goes, for the session's event log and progress output.
public enum RunEvent: Sendable, Hashable {
  case stepStarted(StepPath, flowID: FlowID, intent: String)
  case stepFinished(StepResult)
}
