import CrampetEngine
import CrampetExecution
import CrampetPrimitives
import Foundation
import Testing

struct RunProgressTests {
  static let s1 = StepPath(rawValue: "s1")
  static let s2 = StepPath(rawValue: "s2")
  static let called = StepPath(rawValue: "s2/s1")

  @Test
  func stepsLandOnTheRunningFlowCalledFlowsIncluded() throws {
    let progress = Self.progress([
      .runFlowStarted(flowID: "a"),
      .runStepStarted(path: Self.s1, flowID: "a", intent: "Open the sign-in screen"),
      .runStepResult(step: Self.step(Self.s1, in: "a")),
      .runStepStarted(path: Self.s2, flowID: "a", intent: "Sign in"),
      .runStepStarted(path: Self.called, flowID: "auth.sign-in", intent: "Enter the email"),
      .runStepResult(step: Self.step(Self.called, in: "auth.sign-in")),
    ])

    let flow = try #require(progress.running)
    #expect(flow.id == "a")
    #expect(flow.steps.map(\.path) == [Self.s1, Self.s2, Self.called])
    #expect(flow.steps.map(\.isRunning) == [false, true, false])
    #expect(flow.intent(at: Self.called) == "Enter the email")
  }

  /// D30: a flow's evidence is its own; what's written outside a flow (the driver's log) is the
  /// session's.
  @Test
  func evidenceBelongsToTheFlowWritingIt() {
    let progress = Self.progress([
      .artifactCreated(path: "driver.log"),
      .runFlowStarted(flowID: "a"),
      .artifactCreated(path: "a/001-s1.snapshot.json"),
      .runFlowFinished(result: Self.result("a", .failed)),
      .runFlowStarted(flowID: "b"),
      .artifactCreated(path: "b/001-s1.snapshot.json"),
    ])

    #expect(progress.artifacts == ["driver.log"])
    #expect(
      progress.flows.map(\.artifacts) == [["a/001-s1.snapshot.json"], ["b/001-s1.snapshot.json"]])
  }

  @Test
  func aFinishedRunHasItsVerdictAndDuration() {
    let start = Date(timeIntervalSinceReferenceDate: 0)
    var progress = RunProgress()
    let events: [SessionEvent] = [
      .stateChanged(state: .executing, error: nil),
      .runFlowStarted(flowID: "a"),
      .runFlowFinished(result: Self.result("a", .passed)),
      .runFlowStarted(flowID: "b"),
      .runFlowFinished(result: Self.result("b", .error)),
      .stateChanged(state: .completed, error: nil),
    ]
    for (index, event) in events.enumerated() {
      progress.apply(
        SessionEntry(seq: index + 1, at: start.addingTimeInterval(Double(index)), event: event))
    }

    #expect(progress.running == nil)
    #expect(progress.count(.passed) == 1)
    #expect(progress.count(.error) == 1)
    #expect(progress.outcome == .error)
    #expect(progress.duration == .seconds(5))
    #expect(progress.lastSeq == 6)
  }

  /// A result for a flow that isn't the running one (a log cut short, then resumed) is dropped,
  /// not pinned on the wrong flow.
  @Test
  func aResultForAnotherFlowIsDropped() {
    let progress = Self.progress([
      .runFlowStarted(flowID: "a"),
      .runFlowFinished(result: Self.result("b", .passed)),
    ])
    #expect(progress.running?.id == "a")
  }

  @Test
  func eachSelectedFlowThenEachSkippedHasAVerdict() throws {
    let skipped = SessionEvent.SkippedFlow(
      flowID: "d", restrictedBy: "auth.login", environments: ["staging"])
    let progress = Self.progress([
      .stateChanged(state: .queued, error: nil),
      .runSelected(flows: ["a", "b", "c"], skipped: [skipped]),
      .runFlowStarted(flowID: "a"),
      .runFlowFinished(result: Self.result("a", .failed)),
      .runFlowStarted(flowID: "b"),
      .runStepStarted(path: Self.s1, flowID: "b", intent: "Open the screen"),
      .stateChanged(state: .cancelled, error: nil),
    ])

    #expect(progress.selected == ["a", "b", "c"])
    #expect(progress.verdicts.map(\.flowID) == ["a", "b", "c", "d"])
    guard case .finished(_, let result) = progress.verdicts[0],
      case .stopped(let stopped) = progress.verdicts[1],
      case .notRun = progress.verdicts[2],
      case .skipped(let restriction) = progress.verdicts[3]
    else {
      Issue.record("\(progress.verdicts)")
      return
    }
    #expect(result.status == .failed)
    #expect(stopped.steps.last?.path == Self.s1)
    #expect("\(restriction)" == "it calls `auth.login`, which runs only in `staging`")
  }

  /// A log written before `runSelected` still folds: its selection is the flows that started.
  @Test
  func aLogWithoutItsSelectionHasAVerdictPerStartedFlow() {
    let progress = Self.progress([
      .runFlowStarted(flowID: "a"),
      .runFlowFinished(result: Self.result("a", .passed)),
      .runFlowStarted(flowID: "b"),
      .stateChanged(state: .error, error: nil),
    ])

    #expect(progress.selected == nil)
    #expect(progress.verdicts.map(\.flowID) == ["a", "b"])
  }

  @Test
  func recordedEventsReadASessionFolder() throws {
    let folder = FileManager.default.temporaryDirectory
      .appending(path: "RunProgressTests-\(UUID())", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let log = """
      {"seq":1,"at":"2026-10-17T10:23:02Z","event":{"stateChanged":{"state":"queued"}}}
      {"seq":2,"at":"2026-10-17T10:23:03Z","event":{"stateChanged":{"state":"building"}}}

      """
    try Data(log.utf8).write(to: folder.appending(path: "events.ndjson"))

    #expect(try Engine.recordedEvents(inSession: folder).map(\.seq) == [1, 2])
    #expect(try Engine.recordedEvents(inSession: folder, from: 2).map(\.seq) == [2])
  }

  static func progress(_ events: [SessionEvent]) -> RunProgress {
    var progress = RunProgress()
    for (index, event) in events.enumerated() {
      progress.apply(SessionEntry(seq: index + 1, at: .now, event: event))
    }
    return progress
  }

  static func step(_ path: StepPath, in flow: FlowID) -> SessionEvent.StepRecord {
    SessionEvent.StepRecord(
      path: path, flowID: flow, status: .passed, durationMs: 400, warnings: [], error: nil)
  }

  static func result(_ flow: FlowID, _ status: RunResult.Status) -> SessionEvent.FlowRecord {
    SessionEvent.FlowRecord(
      flowID: flow, status: status, durationMs: 1_000, stoppedAt: nil, error: nil, appState: nil)
  }
}
