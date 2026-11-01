import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import Foundation

/// What a session writes to its `events.ndjson`, one per line in `EventLog`'s envelope (D42), and
/// what `events(session, from:)` streams: the session's history, which its UI state and the index
/// (D37) are projections of.
///
/// Payloads are the log's own types, not the domain's (D46): a domain type can change without
/// changing the format, durations are whole milliseconds and step paths are `s1/s3`. Evidence
/// stays in the session's `artifacts/`; the log names its files. Each case encodes as
/// `{"<case>":{<labels>…}}`, so every associated value has a label:
///
/// ```
/// {"runFlowStarted":{"flowID":"auth.sign-in-open-settings"}}
/// ```
///
/// Run sessions only, for now; authoring and heal events are added with those sessions.
public enum SessionEvent: LoggedEvent, Hashable {
  /// The session moved to `state`. A terminal state ends it, at the entry's time; `error` is why
  /// it's `error`.
  case stateChanged(state: SessionState, error: CrampetError?)
  /// What a run session runs, logged right after `queued`: the flows its selection picked, in the
  /// order it runs them, and those it skips because they can't run in its environment (D41). A
  /// view of a past session reads from it the flows the run never got to.
  case runSelected(flows: [FlowID], skipped: [SkippedFlow])
  /// A run session's run: its id, project and setup (the index's `runs` row), and the canonical
  /// text (`Flow.yaml`) of every flow its selection can reach, each once, so the version of every
  /// flow that runs can be rebuilt (D23, D37). The entry's time is when it started.
  case runStarted(runID: RunID, projectID: ProjectID, setup: Run.Setup, flows: [FlowText])
  case runFlowStarted(flowID: FlowID)
  case runStepStarted(path: StepPath, flowID: FlowID, intent: String)
  case runStepResult(step: StepRecord)
  /// A file of the session's evidence was written: its path under `artifacts/` (D30).
  case artifactCreated(path: String)
  /// A flow's run ended, after the results of its steps. The entry's time is when.
  case runFlowFinished(result: FlowRecord)
  case log(level: LogLevel, message: String)
}

/// Where a session is in its state machine (docs/03-domain-model.md, State machines); run
/// sessions' states for now.
public enum SessionState: String, Codable, Sendable, Hashable {
  case queued
  case building
  case preparingDevice
  case executing
  case completed
  case error
  case cancelled
  /// The session's process died before it recorded an end (ADR-0016). A reader derives it from
  /// the lock the writer held; nothing writes it to a log.
  case abandoned

  public var isTerminal: Bool {
    switch self {
    case .completed, .error, .cancelled, .abandoned: true
    case .queued, .building, .preparingDevice, .executing: false
    }
  }
}

extension SessionEvent {
  /// Whether it records the session's end.
  public var isEnd: Bool {
    if case .stateChanged(let state, _) = self { state.isTerminal } else { false }
  }
}

extension SessionEntry {
  /// What ends a followed stream of a session whose process died: never in the log, at the time of
  /// its last write (ADR-0016).
  public static func abandoned(seq: Int, at lastWrite: Date) -> SessionEntry {
    SessionEntry(seq: seq, at: lastWrite, event: .stateChanged(state: .abandoned, error: nil))
  }
}

extension SessionEvent {
  /// A flow's canonical text, as a run's flows are logged.
  public struct FlowText: Codable, Sendable, Hashable {
    public let id: FlowID
    /// `Flow.yaml`: two runs ran the same version when their texts are equal (D23).
    public let text: String

    public init(id: FlowID, text: String) {
      self.id = id
      self.text = text
    }

    public init(_ flow: Flow) {
      self.init(id: flow.id, text: flow.yaml)
    }
  }

  /// A flow the run skips (`FlowLibrary.Restriction`): the flow whose `env` leaves the run's
  /// environment out, `flowID` itself or one it calls, and that flow's `env`.
  public struct SkippedFlow: Codable, Sendable, Hashable {
    public let flowID: FlowID
    public let restrictedBy: FlowID
    public let environments: [String]

    public init(flowID: FlowID, restrictedBy: FlowID, environments: [String]) {
      self.flowID = flowID
      self.restrictedBy = restrictedBy
      self.environments = environments
    }

    public init(_ restriction: FlowLibrary.Restriction) {
      self.init(
        flowID: restriction.flow, restrictedBy: restriction.restrictedBy,
        environments: restriction.environments)
    }
  }

  /// What one step did (`StepResult`), without its snapshot and screenshot, which are evidence.
  public struct StepRecord: Codable, Sendable, Hashable {
    public let path: StepPath
    public let flowID: FlowID
    public let status: StepResult.Status
    public let durationMs: Int
    public let warnings: [StepResult.Warning]
    public let error: CrampetError?

    public init(
      path: StepPath, flowID: FlowID, status: StepResult.Status, durationMs: Int,
      warnings: [StepResult.Warning], error: CrampetError?
    ) {
      self.path = path
      self.flowID = flowID
      self.status = status
      self.durationMs = durationMs
      self.warnings = warnings
      self.error = error
    }

    public init(_ step: StepResult) {
      self.init(
        path: step.path, flowID: step.flowID, status: step.status,
        durationMs: step.duration.milliseconds, warnings: step.warnings, error: step.error)
    }
  }

  /// How one flow's run ended (`RunResult`); its steps are logged as they finish, and the
  /// divergence's snapshot, screenshot and crash report are evidence.
  public struct FlowRecord: Codable, Sendable, Hashable {
    public let flowID: FlowID
    public let status: RunResult.Status
    public let durationMs: Int
    public let stoppedAt: StepPath?
    public let error: CrampetError?
    public let appState: AppState?

    public init(
      flowID: FlowID, status: RunResult.Status, durationMs: Int, stoppedAt: StepPath?,
      error: CrampetError?, appState: AppState?
    ) {
      self.flowID = flowID
      self.status = status
      self.durationMs = durationMs
      self.stoppedAt = stoppedAt
      self.error = error
      self.appState = appState
    }

    public init(_ result: RunResult) {
      self.init(
        flowID: result.flowID, status: result.status, durationMs: result.duration.milliseconds,
        stoppedAt: result.divergence?.path, error: result.divergence?.error,
        appState: result.divergence?.appState)
    }
  }

  public enum LogLevel: String, Codable, Sendable, Hashable {
    case debug
    case info
    case warning
    case error
  }
}

// MARK: - Redaction (D43, boundary 7)

extension SessionEvent {
  /// The event with each secret's value shown as `${secrets.NAME}` in its free text: error
  /// messages and hints, the texts of the alerts a step answered, and log lines. Ids, paths,
  /// states, environment names, a step's intent and a flow's text come from Crampet or the flow
  /// files, never from a secret's value, and are left alone, so a flow's text stays its version
  /// (D23).
  public func redactingSecrets(_ secrets: [String: String]) -> SessionEvent {
    let redaction = SecretRedaction(secrets)
    guard !redaction.isEmpty else { return self }
    return switch self {
    case .stateChanged(let state, let error):
      .stateChanged(state: state, error: error?.redacting(redaction))
    case .runStepResult(let step):
      .runStepResult(step: step.redacting(redaction))
    case .runFlowFinished(let result):
      .runFlowFinished(result: result.redacting(redaction))
    case .log(let level, let message):
      .log(level: level, message: redaction.redacting(message))
    case .runSelected, .runStarted, .runFlowStarted, .runStepStarted, .artifactCreated:
      self
    }
  }
}

extension SessionEvent.StepRecord {
  fileprivate func redacting(_ redaction: SecretRedaction) -> Self {
    Self(
      path: path, flowID: flowID, status: status, durationMs: durationMs,
      warnings: warnings.map { $0.redacting(redaction) }, error: error?.redacting(redaction))
  }
}

extension SessionEvent.FlowRecord {
  fileprivate func redacting(_ redaction: SecretRedaction) -> Self {
    Self(
      flowID: flowID, status: status, durationMs: durationMs, stoppedAt: stoppedAt,
      error: error?.redacting(redaction), appState: appState)
  }
}
