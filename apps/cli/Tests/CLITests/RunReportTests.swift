import ArgumentParser
import CrampetDevice
import CrampetEngine
import CrampetExecution
import CrampetPrimitives
import Foundation
import Testing

@testable import crampet

struct RunReportTests {
  static let folder = SessionFiles(
    url: URL(filePath: "/tmp/sessions/S1", directoryHint: .isDirectory))

  @Test
  func everyFlowPassedExitsZero() {
    let report = Self.report(
      [.stateChanged(state: .executing, error: nil)] + Self.flow("a", .passed)
        + Self.flow("b", .passed) + [.stateChanged(state: .completed, error: nil)])
    #expect(report.exitCode == .success)
  }

  @Test
  func aFailedFlowExitsOne() {
    let report = Self.report(
      Self.flow("a", .passed) + Self.flow("b", .failed)
        + [.stateChanged(state: .completed, error: nil)])
    #expect(report.exitCode == ExitCode(1))
  }

  /// A failure is the app not being as a flow expects; an error later doesn't hide it.
  @Test
  func aFailureWinsOverAnError() {
    let driverExited = CrampetError(code: .driverUnavailable, message: "The driver exited")
    let report = Self.report(
      Self.flow("a", .failed) + Self.flow("b", .error)
        + [.stateChanged(state: .error, error: driverExited)])
    #expect(report.exitCode == ExitCode(1))
  }

  @Test
  func aFlowThatCouldntGoOnExitsTwo() {
    let report = Self.report(
      Self.flow("a", .passed) + Self.flow("b", .error)
        + [.stateChanged(state: .completed, error: nil)])
    #expect(report.exitCode == ExitCode(2))
  }

  @Test
  func aSessionErrorExitsTwoAndKeepsItsError() {
    let failed = CrampetError(code: .buildFailed, message: "The build failed", hint: "See the log")
    let report = Self.report([
      .stateChanged(state: .building, error: nil), .stateChanged(state: .error, error: failed),
    ])
    #expect(report.exitCode == ExitCode(2))
    #expect(report.error == failed)
    #expect(report.summary.contains("Stopped by an error"))
    #expect(report.summary.contains("Not run:\n  a\n  b"), "\(report.summary)")
  }

  @Test
  func aStreamThatEndsEarlyExitsTwo() {
    let report = Self.report(Self.flow("a", .passed))
    #expect(report.exitCode == ExitCode(2))
  }

  @Test
  func aCancelledRunExits130EvenAfterAFailure() {
    let report = Self.report(
      Self.flow("a", .failed) + [.stateChanged(state: .cancelled, error: nil)])
    #expect(report.exitCode == ExitCode(130))
    #expect(report.summary.contains("Cancelled"))
  }

  @Test
  func aFlowStoppedMidwayIsntNotRun() {
    let report = Self.report(
      Self.flow("a", .passed) + [
        .runFlowStarted(flowID: "b"),
        .runStepStarted(path: StepPath(rawValue: "s1"), flowID: "b", intent: "Open the screen"),
        .stateChanged(state: .cancelled, error: nil),
      ])
    let summary = report.summary
    #expect(summary.contains(": 1 passed, 1 stopped"), "\(summary)")
    #expect(summary.contains("- b stopped at s1: Open the screen, before it finished"))
    #expect(!summary.contains("Not run:"), "\(summary)")
  }

  @Test
  func onlyWarningsAndErrorsOfTheLogPrint() {
    var report = RunReport(folder: Self.folder)
    let lines = [
      SessionEvent.log(level: .info, message: "Skipped `b`: it runs only in `staging`"),
      .log(level: .debug, message: "noise"), .log(level: .warning, message: "slow simulator"),
    ].flatMap { report.record(Self.entry($0)) }
    #expect(lines == ["warning: slow simulator"])
  }

  @Test
  func theSelectionPrintsNothingAndTheSummaryNamesWhatDidntRun() {
    var report = RunReport(folder: Self.folder)
    let skipped = SessionEvent.SkippedFlow(flowID: "b", restrictedBy: "b", environments: ["qa"])
    #expect(report.record(Self.entry(.runSelected(flows: ["a"], skipped: [skipped]))).isEmpty)
    _ = report.record(Self.entry(.stateChanged(state: .error, error: nil)))
    let summary = report.summary
    #expect(summary.contains(": 1 skipped, 1 not run"), "\(summary)")
    #expect(summary.contains("Skipped:\n  b: it runs only in `qa`\n\nNot run:\n  a\n"))
  }

  /// A log that can't be read ends the stream early: the report keeps what it saw, and a failed
  /// flow still exits 1.
  @Test
  func followingAStreamThatFailsKeepsTheReport() async {
    let (stream, continuation) = AsyncThrowingStream.makeStream(of: SessionEntry.self)
    for event in Self.flow("a", .failed) { continuation.yield(Self.entry(event)) }
    continuation.finish(throwing: CrampetError(code: .storageFailed, message: "Disk full"))

    let (report, failure) = await RunReport(folder: Self.folder)
      .following(stream)
    #expect((failure as? CrampetError)?.code == .storageFailed)
    #expect(report.results.map(\.flowID) == ["a"])
    #expect(report.exitCode == ExitCode(1))
    #expect(report.summary.contains("✗ a failed at s2"))
  }

  @Test
  func aClockThatStepsBackShowsNoNegativeDuration() {
    var report = RunReport(folder: Self.folder)
    _ = report.record(
      SessionEntry(
        seq: 1, at: Date(timeIntervalSinceReferenceDate: 10),
        event: .stateChanged(state: .queued, error: nil)))
    _ = report.record(
      SessionEntry(
        seq: 2, at: Date(timeIntervalSinceReferenceDate: 9),
        event: .stateChanged(state: .error, error: nil)))
    #expect(report.summary.contains("Stopped by an error in 0.0 s"), "\(report.summary)")
  }

  @Test
  func stepsShowTheirIntentStatusAndError() {
    var report = RunReport(folder: Self.folder)
    let lines = Self.flow("a", .failed).flatMap { report.record(Self.entry($0)) }
    #expect(
      lines == [
        "", "a",
        "  ✓ s1  Open the sign-in screen (0.4 s)",
        "  ✗ s2  Home greets the user (10.0 s)",
        "      TARGET_NOT_FOUND: Nothing matches home.greeting",
        "✗ a failed at s2 in 12.0 s",
      ])
  }

  @Test(arguments: [
    (0, "0.0 s"), (449, "0.4 s"), (59_960, "1 min 0.0 s"), (83_400, "1 min 23.4 s"),
  ])
  func durationsReadTheSameInEveryLocale(_ milliseconds: Int, _ shown: String) {
    var report = RunReport(folder: Self.folder)
    let lines = report.record(
      Self.entry(
        .runFlowFinished(
          result: .init(
            flowID: "a", status: .passed, durationMs: milliseconds, stoppedAt: nil, error: nil,
            appState: nil))))
    #expect(lines == ["✓ a passed in \(shown)"])
  }

  @Test
  func theSummaryNamesTheDivergenceEvidence() {
    let report = Self.report(
      Self.flow("a", .failed) + [.stateChanged(state: .completed, error: nil)])
    let summary = report.summary
    #expect(summary.contains("Completed in "), "\(summary)")
    #expect(summary.contains(": 1 failed"), "\(summary)")
    #expect(summary.contains("✗ a failed at s2: Home greets the user"), "\(summary)")
    #expect(summary.contains("  TARGET_NOT_FOUND: Nothing matches home.greeting"), "\(summary)")
    #expect(summary.contains("  evidence  /tmp/sessions/S1/artifacts/a/divergence.png\n"))
    #expect(summary.contains("            /tmp/sessions/S1/artifacts/a/\n"), "\(summary)")
    #expect(!summary.contains("001-s1"), "every step's snapshot is in the flow's folder")
    #expect(summary.hasSuffix("Session: /tmp/sessions/S1/"), "\(summary)")
  }

  /// `--junit` reads the same fold as the summary: the flows, with the summary's evidence.
  @Test
  func theJUnitReportIsTheSummarys() {
    let xml = Self.report(
      Self.flow("a", .failed) + [.stateChanged(state: .cancelled, error: nil)]
    ).junit.xml
    #expect(xml.contains(#"<testcase name="a" classname="crampet" time="12.000">"#), "\(xml)")
    #expect(xml.contains("/tmp/sessions/S1/artifacts/a/divergence.png"), "\(xml)")
    #expect(xml.contains(#"<skipped message="not run: the run was cancelled"/>"#), "\(xml)")
  }

  // MARK: - Support

  /// The report of a run that selected `a` and `b`.
  static func report(_ events: [SessionEvent]) -> RunReport {
    var report = RunReport(folder: folder)
    let selected = SessionEvent.runSelected(flows: ["a", "b"], skipped: [])
    for event in [selected] + events { _ = report.record(entry(event)) }
    return report
  }

  static func entry(_ event: SessionEvent) -> SessionEntry {
    SessionEntry(seq: 1, at: Date(timeIntervalSinceReferenceDate: 0), event: event)
  }

  /// A flow's events: step s1 passes; then, unless the flow passed, s2 stops it.
  static func flow(_ id: FlowID, _ status: RunResult.Status) -> [SessionEvent] {
    let s1 = StepPath(rawValue: "s1")
    let s2 = StepPath(rawValue: "s2")
    let notFound = CrampetError(code: .targetNotFound, message: "Nothing matches home.greeting")
    var events: [SessionEvent] = [
      .runFlowStarted(flowID: id),
      .runStepStarted(path: s1, flowID: id, intent: "Open the sign-in screen"),
      .runStepResult(
        step: .init(
          path: s1, flowID: id, status: .passed, durationMs: 400, warnings: [], error: nil)),
      .artifactCreated(path: "\(id)/001-s1.snapshot.json"),
    ]
    if status != .passed {
      events += [
        .runStepStarted(path: s2, flowID: id, intent: "Home greets the user"),
        .runStepResult(
          step: .init(
            path: s2, flowID: id, status: .failed, durationMs: 10_000, warnings: [],
            error: notFound)),
        .artifactCreated(path: "\(id)/divergence.png"),
      ]
    }
    events.append(
      .runFlowFinished(
        result: .init(
          flowID: id, status: status, durationMs: 12_000, stoppedAt: status == .passed ? nil : s2,
          error: status == .passed ? nil : notFound, appState: .foreground)))
    return events
  }
}
