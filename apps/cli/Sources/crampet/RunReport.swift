import ArgumentParser
import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation

/// What `crampet run` prints as a run session goes, and its exit code: lines for each event over
/// `RunProgress`, the fold the app shows too (D51), so it says only what the log says.
struct RunReport: Sendable {
  let folder: SessionFiles
  private(set) var progress = RunProgress()

  init(folder: SessionFiles) {
    self.folder = folder
  }

  init(_ handle: RunHandle) {
    self.init(folder: handle.folder)
  }

  /// `Running 3 flows: a, b and c`, printed before the session's events are read.
  static func header(_ handle: RunHandle) -> String {
    let flows = handle.flows
    return "Running \(flows.count) flow\(flows.count == 1 ? "" : "s"): "
      + flows.map(\.rawValue).listed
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

  /// Why the session ended `error`.
  var error: CrampetError? { progress.error }
  var results: [SessionEvent.FlowRecord] { progress.results }

  /// Takes in the session's next entry and returns the lines that show it.
  mutating func record(_ entry: SessionEntry) -> [String] {
    progress.apply(entry)
    switch entry.event {
    case .stateChanged(let state, _):
      return switch state {
      case .building: ["Building the app and the driver…"]
      case .preparingDevice: ["Preparing the simulator…"]
      case .queued, .executing, .completed, .error, .cancelled, .abandoned: []
      }
    case .runSelected:
      // The header named the flows; the summary names those skipped and not run.
      return []
    case .runStarted(_, _, let setup, _):
      let app = setup.build.map { ", app \($0.prefix(12))" } ?? ""
      return [
        """
        Running on \(setup.deviceName), \(setup.osName) \(setup.osVersion), \(setup.locale)\(app)
        """
      ]
    case .runFlowStarted(let flow):
      return ["", flow.rawValue]
    case .runStepStarted, .artifactCreated:
      return []
    case .runStepResult(let step):
      return step.lines(intent: progress.flows.last?.intent(at: step.path))
    case .runFlowFinished(let result):
      return result.lines
    case .log(let level, let message):
      return SessionEvent.printed(level, message)
    case .authoringStarted, .authoringStateChanged, .planProposed, .planEdited,
      .planRevisionRequested, .planApproved, .agentStarted, .agentSaid, .agentSpent, .questionAsked,
      .questionAnswered,
      .traceAction, .traceStepMarked, .traceFinished, .explorationFinished, .recordingRejected,
      .recordingApproved, .draftReviewed, .draftSynthesized, .draftVerified, .flowSaved:
      return []
    }
  }

  /// How the run ended: the counts, then each flow that didn't pass with its evidence, those
  /// skipped and those it didn't get to, and the session's folder.
  var summary: String {
    var didntPass: [(RunProgress.Flow, SessionEvent.FlowRecord)] = []
    var stopped: [RunProgress.Flow] = []
    var skipped: [FlowLibrary.Restriction] = []
    var notRun: [FlowID] = []
    var passed = 0
    for verdict in progress.verdicts {
      switch verdict {
      case .finished(_, let result) where result.status == .passed: passed += 1
      case .finished(let flow, let result): didntPass.append((flow, result))
      case .stopped(let flow): stopped.append(flow)
      case .skipped(let restriction): skipped.append(restriction)
      case .notRun(let id): notRun.append(id)
      }
    }
    let counts = [
      (passed, "passed"), (didntPass.count { $0.1.status == .failed }, "failed"),
      (didntPass.count { $0.1.status == .error }, "errored"), (stopped.count, "stopped"),
      (skipped.count, "skipped"), (notRun.count, "not run"),
    ].filter { $0.0 > 0 }.map { "\($0.0) \($0.1)" }
    let ending =
      switch progress.state {
      case .completed: "Completed"
      case .cancelled: "Cancelled"
      case .error: "Stopped by an error"
      case .abandoned: "Abandoned"
      case .queued, .building, .preparingDevice, .executing, nil: "Ended early"
      }
    var lines = [
      "",
      "\(ending)\(progress.duration.map { " in \($0.shown)" } ?? ""): "
        + (counts.isEmpty ? "nothing ran" : counts.joined(separator: ", ")),
    ]
    for (flow, result) in didntPass {
      lines.append("")
      lines += result.summary(
        intent: result.stoppedAt.flatMap(flow.intent(at:)), evidence: flow.evidence(in: folder))
    }
    for flow in stopped {
      let step = flow.steps.last.map { " at \($0.path): \($0.intent)" } ?? ""
      lines += ["", "- \(flow.id) stopped\(step), before it finished"]
    }
    if !skipped.isEmpty {
      lines += ["", "Skipped:"] + skipped.map { "  \($0.flow): \($0)" }
    }
    if !notRun.isEmpty {
      lines += ["", "Not run:"] + notRun.map { "  \($0)" }
    }
    lines += ["", "Session: \(folder.url.path(percentEncoded: false))"]
    return lines.joined(separator: "\n")
  }

  var outcome: RunOutcome { progress.outcome }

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

  /// The JUnit XML of the run so far (`--junit`), from the same verdicts as the summary.
  var junit: JUnitReport {
    JUnitReport(progress, folder: folder)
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
    lines += error?.lines.map { "  \($0)" } ?? []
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

extension SessionEvent {
  /// A `log` entry as `crampet` prints it: only warnings and errors print; the log keeps every
  /// line.
  static func printed(_ level: LogLevel, _ message: String) -> [String] {
    level == .warning || level == .error ? ["\(level): \(message)"] : []
  }
}
