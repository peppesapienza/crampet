import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Foundation
import GRDB
import Testing

@testable import CrampetExecution
@testable import CrampetPersistence

/// `SQLiteRunRepository` on an in-memory index: runs, results with their steps, and flow versions
/// stored once (D23).
struct RunRepositoryTests {
  static let project: ProjectID = "8E2F0B6C-3A51-4D0B-9C1E-5B7A1F2D4C33"
  static let start = Date(timeIntervalSince1970: 1_791_900_000)
  static let login = "id: auth.login\nintent: Sign in\nsteps: []\n"
  static let pay = "id: pay.card\nintent: Pay by card\nsteps: []\n"

  let store: IndexStore
  let runs: SQLiteRunRepository

  init() async throws {
    store = try IndexStore.inMemory()
    runs = SQLiteRunRepository(store: store)
    try await SQLiteProjectRepository(store: store).record(
      Self.project, root: URL(filePath: "/work/app"), at: Self.start)
  }

  @Test func recordsARunAndReadsItBack() async throws {
    let run = try await startRun()
    #expect(try await runs.run(run.id) == run)

    try await runs.finish(run.id, status: .completed, at: Self.start + 60)

    let finished = try #require(try await runs.run(run.id))
    #expect(finished.status == .completed)
    #expect(finished.finishedAt == Self.start + 60)
    #expect(finished.setup == run.setup)
    #expect(try await runs.run(RunID()) == nil)
  }

  @Test func findsTheRunOfASession() async throws {
    let run = try await startRun()
    _ = try await startRun(at: Self.start + 600)

    #expect(try await runs.run(inSession: run.sessionID) == run)
    #expect(try await runs.run(inSession: SessionID()) == nil)
  }

  @Test func sameCanonicalTextIsTheSameVersion() async throws {
    let first = try await startRun()
    let second = try await startRun(at: Self.start + 600)

    let a = try await runs.append(
      passed("auth.login"), flows: ["auth.login": Self.login], finishedAt: Self.start + 10,
      to: first.id)
    let b = try await runs.append(
      passed("auth.login"), flows: ["auth.login": Self.login], finishedAt: Self.start + 610,
      to: second.id)
    let edited = try await runs.append(
      passed("auth.login"), flows: ["auth.login": Self.login + "tags: [smoke]\n"],
      finishedAt: Self.start + 620, to: second.id)

    #expect(a.version == b.version)
    #expect(edited.version != a.version)
    #expect(try await runs.flowText(a.version) == Self.login)
    #expect(try await runs.flowText(FlowSnapshotID(rawValue: 999)) == nil)
  }

  @Test func aSharedLookupKeyStillComparesTexts() async throws {
    let run = try await startRun()
    let other = try await store.writer.write { db in
      try db.execute(
        sql: "INSERT INTO flow_snapshots (text_key, text) VALUES (?, ?)",
        arguments: [Self.login.lookupKey, "another flow with the same key"])
      return FlowSnapshotID(rawValue: db.lastInsertedRowID)
    }

    let recorded = try await runs.append(
      passed("auth.login"), flows: ["auth.login": Self.login], finishedAt: Self.start,
      to: run.id)

    #expect(recorded.version != other)
    #expect(try await runs.flowText(recorded.version) == Self.login)
  }

  @Test func theSchemaStoresATextOnce() async throws {
    let insert = "INSERT INTO flow_snapshots (text_key, text) VALUES (?, ?)"
    let arguments: StatementArguments = [Self.login.lookupKey, Self.login]
    try await store.writer.write { try $0.execute(sql: insert, arguments: arguments) }

    await #expect(throws: DatabaseError.self) {
      try await store.writer.write { try $0.execute(sql: insert, arguments: arguments) }
    }
  }

  @Test func theSchemaKeepsAGitRevisionWhole() async throws {
    let run = try await startRun()
    await #expect(throws: DatabaseError.self) {
      try await store.writer.write { db in
        try db.execute(
          sql: "UPDATE runs SET git_dirty = NULL WHERE id = ?", arguments: [run.id.description])
      }
    }
  }

  @Test func keepsStepsErrorsAndTheVersionsOfCalledFlows() async throws {
    let run = try await startRun()
    let error = CrampetError(
      code: .selectorNotFound, message: "No element matches", hint: "Check the label")
    let result = RunResult(
      flowID: "pay.card", status: .failed, duration: .milliseconds(4_250),
      steps: [
        step(["s1", "s1"], flow: "auth.login"),
        step(
          ["s1"], flow: "pay.card",
          warnings: [
            .selectorDrift(fallback: 1), .noEffect,
            .interruption(
              alert: DeviceAlert(title: "Allow?", message: nil, buttons: ["Allow"]),
              pressed: "Allow"),
          ]),
        step(["s2"], flow: "pay.card", status: .failed, error: error),
      ],
      divergence: Divergence(
        path: StepPath(["s2"]), flowID: "pay.card", intent: "Pay", error: error, snapshot: nil,
        screenshot: nil, appState: nil, crash: nil))

    let recorded = try await runs.append(
      result, flows: ["pay.card": Self.pay, "auth.login": Self.login, "unused": "x"],
      finishedAt: Self.start + 5, to: run.id)
    let login = try await runs.append(
      passed("auth.login"), flows: ["auth.login": Self.login], finishedAt: Self.start + 9,
      to: run.id)

    let results = try await runs.results(in: run.id)
    #expect(results == [recorded, login])
    let stored = results[0]
    #expect(stored.calledVersions == ["auth.login": login.version])
    #expect(try await runs.flowText(stored.version) == Self.pay)
    #expect(stored.status == .failed)
    #expect(stored.duration == .milliseconds(4_250))
    #expect(stored.stoppedAt == StepPath(["s2"]))
    #expect(stored.error == error)
    #expect(stored.steps == result.steps.map(recordedStep))
  }

  @Test func readsBackExactlyWhatItReturns() async throws {
    let start = Date(timeIntervalSinceReferenceDate: 812_345_678.123_456_7)
    let run = try await startRun(at: start)
    #expect(try await runs.run(run.id) == run)

    let result = RunResult(
      flowID: "auth.login", status: .passed, duration: .nanoseconds(1_234_567_891),
      steps: [
        StepResult(
          path: StepPath(["s1"]), flowID: "auth.login", status: .passed,
          duration: .microseconds(5_678), warnings: [], error: nil, snapshot: nil,
          screenshot: nil)
      ], divergence: nil)
    let recorded = try await runs.append(
      result, flows: ["auth.login": Self.login], finishedAt: start + 1.000_000_1, to: run.id)

    #expect(recorded.duration == .milliseconds(1_234))
    #expect(recorded.steps.map(\.duration) == [.milliseconds(5)])
    #expect(try await runs.results(in: run.id) == [recorded])
  }

  @Test func aRunsStatusAndFinishTimeAgree() async throws {
    let setup = try #require(try await runs.run(try await startRun().id)).setup
    for (status, finishedAt) in [(Run.Status.running, Self.start), (.completed, nil)] {
      await expectCode(.invalidArguments) {
        try await runs.insert(
          Run(
            projectID: Self.project, sessionID: SessionID(), setup: setup, startedAt: Self.start,
            status: status, finishedAt: finishedAt))
      }
    }
  }

  @Test func preconditionsKeepAnEmptyPath() async throws {
    let run = try await startRun()
    let error = CrampetError(code: .appNotRunning, message: "Launch failed")
    let result = RunResult(
      flowID: "auth.login", status: .error, duration: .zero, steps: [],
      divergence: Divergence(
        path: .preconditions, flowID: "auth.login", intent: "Sign in", error: error,
        snapshot: nil, screenshot: nil, appState: nil, crash: nil))

    try await runs.append(
      result, flows: ["auth.login": Self.login], finishedAt: Self.start, to: run.id)

    #expect(try await runs.results(in: run.id).first?.stoppedAt == .preconditions)
  }

  @Test func historyIsNewestFirstAndPerProject() async throws {
    let other: ProjectID = "other"
    try await SQLiteProjectRepository(store: store).record(
      other, root: URL(filePath: "/work/other"), at: Self.start)
    let old = try await startRun()
    let new = try await startRun(at: Self.start + 600)
    let elsewhere = try await startRun(in: other, at: Self.start + 900)
    let flows: [FlowID: String] = ["auth.login": Self.login]
    try await runs.append(passed("auth.login"), flows: flows, finishedAt: Self.start, to: old.id)
    try await runs.append(
      failed("auth.login"), flows: flows, finishedAt: Self.start + 600, to: new.id)
    try await runs.append(
      passed("auth.login"), flows: flows, finishedAt: Self.start + 900, to: elsewhere.id)

    let history = try await runs.history(
      of: "auth.login", in: Self.project, status: nil, limit: 10)
    #expect(history.map(\.runID) == [new.id, old.id])
    let lastGreen = try await runs.history(
      of: "auth.login", in: Self.project, status: .passed, limit: 1)
    #expect(lastGreen.map(\.runID) == [old.id])
    let before = try await runs.history(
      of: "auth.login", in: Self.project, status: nil, finishedBy: Self.start + 300, limit: 10)
    #expect(before.map(\.runID) == [old.id])
    #expect(try await runs.runs(in: Self.project, limit: 10).map(\.id) == [new.id, old.id])
    #expect(try await runs.runs(in: Self.project, limit: 1).map(\.id) == [new.id])
  }

  @Test func latestResultsAreTheNewestOfEachFlowInTheProject() async throws {
    let other: ProjectID = "other"
    try await SQLiteProjectRepository(store: store).record(
      other, root: URL(filePath: "/work/other"), at: Self.start)
    let old = try await startRun()
    let new = try await startRun(at: Self.start + 600)
    let elsewhere = try await startRun(in: other, at: Self.start + 900)
    let flows: [FlowID: String] = ["auth.login": Self.login, "pay.card": Self.pay]
    try await runs.append(passed("auth.login"), flows: flows, finishedAt: Self.start, to: old.id)
    try await runs.append(passed("pay.card"), flows: flows, finishedAt: Self.start, to: old.id)
    try await runs.append(
      failed("auth.login"), flows: flows, finishedAt: Self.start + 600, to: new.id)
    try await runs.append(
      passed("pay.card"), flows: flows, finishedAt: Self.start + 900, to: elsewhere.id)

    let latest = try await runs.latestResults(in: Self.project)

    #expect(latest.keys.sorted() == ["auth.login", "pay.card"])
    #expect(latest["auth.login"]?.runID == new.id)
    #expect(latest["auth.login"]?.status == .failed)
    #expect(latest["pay.card"]?.runID == old.id)
    #expect(latest["auth.login"]?.steps.count == 1)
    #expect(try await runs.latestResults(in: "empty").isEmpty)
  }

  @Test func aFinishedRunCantChange() async throws {
    let run = try await startRun()
    await expectCode(.invalidArguments) {
      try await runs.finish(run.id, status: .running, at: Self.start + 1)
    }
    try await runs.finish(run.id, status: .cancelled, at: Self.start + 1)

    await expectCode(.invalidArguments) {
      try await runs.append(
        passed("auth.login"), flows: ["auth.login": Self.login], finishedAt: Self.start + 2,
        to: run.id)
    }
    await expectCode(.invalidArguments) {
      try await runs.finish(run.id, status: .completed, at: Self.start + 3)
    }
    await expectCode(.invalidArguments) {
      try await runs.finish(RunID(), status: .completed, at: Self.start + 3)
    }
  }

  @Test func everyFlowThatRanNeedsItsText() async throws {
    let run = try await startRun()
    let result = RunResult(
      flowID: "pay.card", status: .passed, duration: .zero,
      steps: [step(["s1", "s1"], flow: "auth.login")], divergence: nil)

    await expectCode(.invalidArguments) {
      try await runs.append(
        result, flows: ["pay.card": Self.pay], finishedAt: Self.start, to: run.id)
    }
    #expect(try await runs.results(in: run.id).isEmpty)
  }

  @Test func aRunNeedsAKnownProject() async throws {
    await expectCode(.storageFailed) {
      try await startRun(in: "unknown")
    }
  }

  @discardableResult
  func startRun(in project: ProjectID = Self.project, at date: Date = Self.start) async throws
    -> Run
  {
    let run = Run(
      projectID: project, sessionID: SessionID(),
      setup: Run.Setup(
        platform: .ios, deviceName: "iPhone 17", osName: "iOS", osVersion: OSVersion([27, 0]),
        locale: .standard, build: "b1d", revision: Run.Revision(commit: "abc123", isDirty: true),
        trigger: .cli, environment: "staging", healMode: .off),
      startedAt: date)
    try await runs.insert(run)
    return run
  }

  func passed(_ flow: FlowID) -> RunResult {
    RunResult(
      flowID: flow, status: .passed, duration: .seconds(1), steps: [step(["s1"], flow: flow)],
      divergence: nil)
  }

  func failed(_ flow: FlowID) -> RunResult {
    let error = CrampetError(code: .timeout, message: "Timed out")
    return RunResult(
      flowID: flow, status: .failed, duration: .seconds(1),
      steps: [step(["s1"], flow: flow, status: .failed, error: error)],
      divergence: Divergence(
        path: StepPath(["s1"]), flowID: flow, intent: "Tap", error: error, snapshot: nil,
        screenshot: nil, appState: nil, crash: nil))
  }

  func step(
    _ path: [Step.ID], flow: FlowID, status: StepResult.Status = .passed,
    warnings: [StepResult.Warning] = [], error: CrampetError? = nil
  ) -> StepResult {
    StepResult(
      path: StepPath(path), flowID: flow, status: status, duration: .milliseconds(120),
      warnings: warnings, error: error, snapshot: nil, screenshot: nil)
  }

  func recordedStep(_ step: StepResult) -> RecordedStep {
    RecordedStep(
      path: step.path, flowID: step.flowID, status: step.status, duration: step.duration,
      warnings: step.warnings, error: step.error)
  }
}
