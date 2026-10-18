import ArgumentParser
import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import Foundation

/// What `crampet run` prints as a run session goes, and its exit code: a projection of the
/// session's events (D51), so it says only what the log says.
struct RunReport: Sendable {
  let flows: [FlowID]
  let skipped: [FlowLibrary.Restriction]
  let folder: SessionFolder
  private(set) var state: SessionState?
  /// Why the session ended `error`.
  private(set) var error: CrampetError?
  private(set) var results: [SessionEvent.FlowRecord] = []
  private var failures: [Failure] = []
  private var started: Date?
  /// From the first event to the terminal one.
  private var duration: Duration?
  /// The intents of the running flow's steps, for its results, which don't repeat them.
  private var intents: [StepPath: String] = [:]
  /// The running flow's evidence, as paths under `artifacts/`.
  private var artifacts: [String] = []
  /// The flow that's running and its step, if one has started: the one a cancel or an error
  /// stops.
  private var running: (flow: FlowID, step: StepPath?)?

  /// A flow that didn't pass, as the summary shows it.
  private struct Failure: Sendable {
    let result: SessionEvent.FlowRecord
    /// The intent of the step it stopped at.
    let intent: String?
    /// Its files under `artifacts/` (D30).
    let artifacts: [String]
  }

  init(flows: [FlowID], skipped: [FlowLibrary.Restriction] = [], folder: SessionFolder) {
    self.flows = flows
    self.skipped = skipped
    self.folder = folder
  }

  init(_ handle: RunHandle) {
    self.init(flows: handle.flows, skipped: handle.skipped, folder: handle.folder)
  }

  /// Records `entries` to their end, printing each one's lines; returns the report and why the
  /// stream ended early, if it did.
  func following(_ entries: AsyncThrowingStream<SessionEntry, any Error>) async -> (
    RunReport, (any Error)?
  ) {
    var report = self
    do {
      for try await entry in entries {
        for line in report.record(entry) { print(line) }
      }
      return (report, nil)
    } catch {
      return (report, error)
    }
  }

  var header: String {
    "Running \(flows.count) flow\(flows.count == 1 ? "" : "s"): " + flows.map(\.rawValue).listed
  }

  /// Takes in the session's next entry and returns the lines that show it.
  mutating func record(_ entry: SessionEntry) -> [String] {
    let started = started ?? entry.at
    self.started = started
    switch entry.event {
    case .stateChanged(let state, let error):
      self.state = state
      self.error = error
      if state.isTerminal { duration = .seconds(entry.at.timeIntervalSince(started)) }
      return switch state {
      case .building: ["Building the app and the driver…"]
      case .preparingDevice: ["Preparing the simulator…"]
      case .queued, .executing, .completed, .error, .cancelled: []
      }
    case .runStarted(_, _, let setup, _):
      let app = setup.build.map { ", app \($0.prefix(12))" } ?? ""
      return [
        """
        Running on \(setup.deviceName), \(setup.osName) \(setup.osVersion), \(setup.locale)\(app)
        """
      ]
    case .runFlowStarted(let flow):
      intents = [:]
      artifacts = []
      running = (flow, nil)
      return ["", flow.rawValue]
    case .runStepStarted(let path, _, let intent):
      intents[path] = intent
      running?.step = path
      return []
    case .runStepResult(let step):
      return step.lines(intent: intents[step.path])
    case .artifactCreated(let path):
      artifacts.append(path)
      return []
    case .runFlowFinished(let result):
      results.append(result)
      running = nil
      if result.status != .passed {
        failures.append(
          Failure(
            result: result, intent: result.stoppedAt.flatMap { intents[$0] },
            artifacts: artifacts))
      }
      return result.lines
    case .log(let level, let message):
      // Info lines (the skipped flows, for now) are the summary's; the log keeps them all.
      return level == .warning || level == .error ? ["\(level): \(message)"] : []
    }
  }

  /// How the run ended: the counts, then each flow that didn't pass with its evidence, those
  /// skipped and those it didn't get to, and the session's folder.
  var summary: String {
    let started = Set(results.map(\.flowID) + [running?.flow].compactMap(\.self))
    let notRun = flows.filter { !started.contains($0) }
    let counts = [
      (results.count { $0.status == .passed }, "passed"),
      (results.count { $0.status == .failed }, "failed"),
      (results.count { $0.status == .error }, "errored"), (running == nil ? 0 : 1, "stopped"),
      (skipped.count, "skipped"), (notRun.count, "not run"),
    ].filter { $0.0 > 0 }.map { "\($0.0) \($0.1)" }
    let ending =
      switch state {
      case .completed: "Completed"
      case .cancelled: "Cancelled"
      case .error: "Stopped by an error"
      case .queued, .building, .preparingDevice, .executing, nil: "Ended early"
      }
    var lines = [
      "",
      "\(ending)\(duration.map { " in \($0.shown)" } ?? ""): "
        + (counts.isEmpty ? "nothing ran" : counts.joined(separator: ", ")),
    ]
    for failure in failures {
      lines.append("")
      lines += failure.result.summary(intent: failure.intent, evidence: evidence(of: failure))
    }
    if let running {
      let step = running.step.map { " at \($0)" + (intents[$0].map { ": \($0)" } ?? "") } ?? ""
      lines += ["", "- \(running.flow) stopped\(step), before it finished"]
    }
    if !skipped.isEmpty {
      lines += ["", "Skipped:"] + skipped.map { "  \($0.flow): \($0)" }
    }
    if !notRun.isEmpty, state != .completed {
      lines += ["", "Not run:"] + notRun.map { "  \($0)" }
    }
    lines += ["", "Session: \(folder.url.path(percentEncoded: false))"]
    return lines.joined(separator: "\n")
  }

  var outcome: RunOutcome { RunOutcome(state: state, results: results) }

  /// 130 when cancelled, as a shell reports an interrupt; 1 when a flow failed; 2 when the run
  /// or a flow couldn't go on; 0 when every flow it ran passed.
  var exitCode: ExitCode {
    switch outcome {
    case .passed: .success
    case .failed: ExitCode(1)
    case .error: ExitCode(2)
    case .cancelled: ExitCode(130)
    }
  }

  /// Full paths of the files a flow left where it stopped (the screen, the snapshot, the crash
  /// report), then of its folder when its steps left files of their own.
  private func evidence(of failure: Failure) -> [String] {
    let stopped = failure.artifacts.filter { EvidenceFile.Kind(path: $0) != .step }
    let steps =
      stopped.count < failure.artifacts.count ? [failure.result.flowID.evidenceFolder + "/"] : []
    return (stopped + steps).map {
      folder.artifacts.appending(path: $0).path(percentEncoded: false)
    }
  }
}

extension SessionEvent.StepRecord {
  /// `✓ s1  Open the sign-in screen (0.4 s)`, then its warnings or error, indented.
  fileprivate func lines(intent: String?) -> [String] {
    let mark =
      switch status {
      case .passed: "✓"
      case .failed: "✗"
      case .skipped: "-"
      }
    let duration = Duration.milliseconds(durationMs).shown
    var lines = ["  \(mark) \(path)  \(intent ?? "") (\(duration))"]
    lines += warnings.map { "      warning: \($0.shown)" }
    if let error { lines.append("      \(error.line)") }
    return lines
  }
}

extension SessionEvent.FlowRecord {
  /// `✗ auth.sign-in failed at s5 in 12.0 s`; the error too when it couldn't go on, as no step
  /// showed it.
  fileprivate var lines: [String] {
    let mark = status == .passed ? "✓" : "✗"
    let at = stoppedAt.map { " at \($0)" } ?? ""
    let line = "\(mark) \(flowID) \(outcome)\(at) in \(Duration.milliseconds(durationMs).shown)"
    guard status == .error, let error else { return [line] }
    return [line, "  \(error.line)"]
  }

  /// `✗ auth.sign-in failed at s5: Home greets the signed-in user`, then why and the evidence.
  fileprivate func summary(intent: String?, evidence: [String]) -> [String] {
    let step = stoppedAt.map { " at \($0)" + (intent.map { ": \($0)" } ?? "") } ?? ""
    var lines = ["✗ \(flowID) \(outcome)\(step)"]
    if let error {
      lines.append("  \(error.line)")
      if let hint = error.hint { lines.append("  hint: \(hint)") }
    }
    if let appState, appState != .foreground { lines.append("  app: \(appState.rawValue)") }
    for (index, path) in evidence.enumerated() {
      lines.append((index == 0 ? "  evidence  " : "            ") + path)
    }
    return lines
  }

  private var outcome: String {
    switch status {
    case .passed: "passed"
    case .failed: "failed"
    case .error: "couldn't go on"
    }
  }
}

extension CrampetError {
  /// `TARGET_NOT_FOUND: Nothing on screen matches …`.
  fileprivate var line: String { "\(code.rawValue): \(message)" }
}

extension StepResult.Warning {
  fileprivate var shown: String {
    switch self {
    case .selectorDrift(let fallback):
      "the selector didn't match; fallback \(fallback + 1) did"
    case .noEffect: "nothing on screen changed"
    case .interruption(let alert, let pressed):
      "answered “\(alert.title ?? alert.message ?? "a system prompt")” with \(pressed)"
    }
  }
}
