import CrampetDevice
import CrampetDeviceTestSupport
import CrampetExecution
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetEngine

/// Run sessions on a fake platform: the state machine, what's logged, indexed and kept as
/// evidence, replaying and following the log, and cancelling.
struct EngineRunTests {
  // MARK: A run

  @Test func aRunGoesThroughItsStatesAndRecordsEverything() async throws {
    let (engine, platform, project) = try await Self.setUp()

    let handle = try await engine.startRun(project, RunRequest(device: FakeLifecycle.id))
    let entries = try await Self.collect(engine.events(handle.session))

    #expect(handle.flows == ["a.home", "b.next", "c.missing"])
    #expect(handle.skipped.map(\.flow) == ["d.staging"])
    #expect(
      entries.map(\.event.summary) == [
        "state queued",
        "selected [a.home, b.next, c.missing] skipped [d.staging (staging)]",
        // The flow-set checks' warnings (O9).
        """
        warning a/home.flow.yaml: Nothing is asserted after `s2`, the last action: the flow \
        passes whatever it did
        """,
        "state building",
        "state preparingDevice",
        "artifact driver.log",
        "runStarted iPhone 17 iOS 27.0 en_US 0123456789abcdef [a.home, b.next, c.missing]",
        "state executing",
        "flow a.home",
        "step a.home s1", "result a.home s1 passed",
        "step a.home s2", "result a.home s2 passed",
        "artifact a.home/001-s1.snapshot.json", "artifact a.home/002-s2.snapshot.json",
        "finished a.home passed",
        "flow b.next",
        "step b.next s1", "result b.next s1 passed",
        "artifact b.next/001-s1.snapshot.json",
        "finished b.next passed",
        "flow c.missing",
        "step c.missing s1", "result c.missing s1 failed",
        "artifact c.missing/001-s1.snapshot.json",
        "artifact c.missing/divergence.snapshot.json", "artifact c.missing/divergence.png",
        "finished c.missing failed",
        "state completed",
      ])
    #expect(entries.map(\.seq) == Array(1...entries.count))
    #expect(platform.builds.received.map(\.force) == [false])
    // The device boots while the app and the driver build.
    #expect(Set(platform.log.prefix(2)) == ["buildDriver", "boot id sim-1 in en_US"])
    #expect(platform.log.dropFirst(2) == ["install App.app", "startDriver sim-1", "stopDriver"])

    // The index: the run, from `runStarted` to the terminal entry, and each flow's result.
    let runs = SQLiteRunRepository(store: try await engine.index())
    let run = try #require(try await runs.run(handle.run))
    let started = try #require(entries.first { $0.event.summary.hasPrefix("runStarted") })
    #expect(run.status == .completed)
    #expect(run.sessionID == handle.session)
    #expect(run.startedAt == started.at)
    #expect(run.finishedAt == entries.last?.at)
    #expect(run.setup.build == "0123456789abcdef")
    #expect(run.setup.environment == nil)
    let results = try await runs.results(in: handle.run)
    #expect(results.map(\.flowID) == ["a.home", "b.next", "c.missing"])
    #expect(results.map(\.status) == [.passed, .passed, .failed])
    #expect(try await runs.flowText(results[0].version) == Self.flows["a/home.flow.yaml"])

    // The evidence (D30), where the events say.
    let artifacts = entries.compactMap { entry in
      if case .artifactCreated(let path) = entry.event, path != "driver.log" { path } else { nil }
    }
    for path in artifacts {
      #expect(
        FileManager.default.fileExists(
          atPath: handle.folder.artifacts.appending(path: path).path(percentEncoded: false)),
        "\(path) wasn't written")
    }
  }

  @Test func aRunCanKeepItsSessionInAnotherDirectory() async throws {
    let (engine, _, project) = try await Self.setUp()
    let directory = try TestProjects.folder()

    let handle = try await engine.startRun(
      project,
      RunRequest(flows: ["b.next"], device: FakeLifecycle.id, artifactsDirectory: directory))
    _ = try await Self.collect(engine.events(handle.session))

    #expect(handle.folder.url.standardizedFileURL.deletingLastPathComponent() == directory)
    #expect(
      FileManager.default.fileExists(atPath: handle.folder.events.path(percentEncoded: false)))
  }

  @Test func theLogHidesTheEnvironmentsSecrets() async throws {
    let (engine, _, project) = try await Self.setUp(staging: "SECRET_PIN=4321\n")

    let handle = try await engine.startRun(
      project, RunRequest(flows: ["d.staging"], environment: "staging", device: FakeLifecycle.id))
    let entries = try await Self.collect(engine.events(handle.session))

    let failure = entries.compactMap { entry in
      if case .runFlowFinished(let result) = entry.event { result.error?.message } else { nil }
    }
    #expect(failure.count == 1)
    #expect(failure.allSatisfy { $0.contains("${secrets.PIN}") && !$0.contains("4321") })
    // The flow's own text has the value, as written: a flow's text is its version (D23).
    let lines = try String(contentsOf: handle.folder.events, encoding: .utf8)
      .split(separator: "\n").filter { !$0.contains(#""runStarted""#) }
    #expect(!lines.contains { $0.contains("4321") })
  }

  /// XCTest logs every text the driver types, so the driver's log hides the same values (#128).
  @Test func theDriversLogHidesTheEnvironmentsSecrets() async throws {
    let (engine, _, project) = try await Self.setUp(staging: "SECRET_PIN=4321\n", typed: "4321")

    let handle = try await engine.startRun(
      project, RunRequest(flows: ["d.staging"], environment: "staging", device: FakeLifecycle.id))
    _ = try await Self.collect(engine.events(handle.session))

    let log = handle.folder.artifacts.appending(path: "driver.log")
    #expect(
      try String(contentsOf: log, encoding: .utf8) == "Type '${secrets.PIN}' into Application\n")
  }

  // MARK: Failing before the run

  @Test func aBuildThatFailsEndsTheSessionWithoutARun() async throws {
    let failure = CrampetError(code: .buildFailed, message: "App didn't build", hint: "See log")
    let (engine, platform, project) = try await Self.setUp(buildFailure: failure)

    let handle = try await engine.startRun(project, RunRequest(device: FakeLifecycle.id))
    let entries = try await Self.collect(engine.events(handle.session))

    #expect(entries.last?.event == .stateChanged(state: .error, error: failure))
    #expect(!entries.contains { $0.event.summary.hasPrefix("runStarted") })
    #expect(!platform.log.contains { $0.hasPrefix("startDriver") })
    let runs = SQLiteRunRepository(store: try await engine.index())
    #expect(try await runs.run(handle.run) == nil)
  }

  @Test(arguments: [
    (RunRequest(flows: ["nope"], device: FakeLifecycle.id), CrampetError.Code.invalidArguments),
    (RunRequest(tags: ["nope"], device: FakeLifecycle.id), .invalidArguments),
    (RunRequest(environment: "prod", device: FakeLifecycle.id), .invalidArguments),
    (RunRequest(flows: ["d.staging"], device: FakeLifecycle.id), .invalidArguments),
    (
      RunRequest(flows: ["e.vars"], environment: "staging", device: FakeLifecycle.id),
      .invalidArguments
    ),
    (RunRequest(device: FakeLifecycle.id, heal: .propose), .unsupported),
    (RunRequest(), .configInvalid),
  ])
  func aRunThatCantStartThrowsAndLeavesNoSession(
    _ request: RunRequest, _ code: CrampetError.Code
  ) async throws {
    let (engine, platform, project) = try await Self.setUp(extraFlows: [
      "e/vars.flow.yaml": Self.flow(
        "e.vars", step: #"assertVisible: { selector: { text: "${vars.API_HOST}" } }"#)
    ])

    let error = await #expect(throws: CrampetError.self) {
      try await engine.startRun(project, request)
    }

    #expect(error?.code == code)
    #expect(platform.builds.received.isEmpty && platform.log.isEmpty)
    let sessions = engine.configuration.store.appending(path: "projects")
    #expect(!FileManager.default.fileExists(atPath: sessions.path(percentEncoded: false)))
  }

  // MARK: Events

  @Test func eventsReplayFromANumber() async throws {
    let (engine, _, project) = try await Self.setUp()
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))
    let all = try await Self.collect(engine.events(handle.session))

    let replayed = try await Self.collect(engine.events(handle.session, from: 4))

    #expect(replayed == Array(all.dropFirst(3)))
    #expect(replayed == (try EventLog<SessionEvent>.entries(at: handle.folder.events, from: 4)))
  }

  @Test func followersGetEveryEntryOnceInOrder() async throws {
    let (engine, platform, project) = try await Self.setUp(gated: true)
    let handle = try await engine.startRun(project, RunRequest(device: FakeLifecycle.id))

    // Both join while the build waits: one from the start, one from the second entry.
    let fromStart = await engine.events(handle.session)
    let fromSecond = await engine.events(handle.session, from: 2)
    platform.builds.release()
    let (first, second) = try await (Self.collect(fromStart), Self.collect(fromSecond))

    let logged = try EventLog<SessionEvent>.entries(at: handle.folder.events)
    #expect(first == logged)
    #expect(second == Array(logged.dropFirst()))
    #expect(first.last?.event == .stateChanged(state: .completed, error: nil))
  }

  // MARK: Ended sessions (#121)

  @Test func anEndedSessionIsLetGoWithItsSecrets() async throws {
    let (engine, platform, project) = try await Self.setUp(
      gated: true, staging: "SECRET_PIN=4321\n")
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["d.staging"], environment: "staging", device: FakeLifecycle.id))
    // The build waits, so the session is still running here.
    weak var session = await engine.started.running(handle.session)
    #expect(session != nil)

    platform.builds.release()
    _ = try await Self.collect(engine.events(handle.session))

    // Its stream ends once the engine has let go; the session's own task lets go just after.
    #expect(await engine.started.running(handle.session) == nil)
    guard case .ended(let folder) = await engine.started[handle.session] else {
      Issue.record("The session isn't ended")
      return
    }
    #expect(folder.events == handle.folder.events)
    // The session's task lets go of it once its work returns, a moment after the stream ends.
    for _ in 0..<200 where session != nil { try await Task.sleep(for: .milliseconds(10)) }
    #expect(session == nil)
  }

  @Test func theEngineKeepsOnlyTheLastEndedSessionsFolders() async throws {
    let (engine, _, _) = try await Self.setUp()
    let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    var ids: [SessionID] = []
    for _ in 0...Engine.StartedSessions.endedLimit {
      let id = SessionID()
      let folder = SessionFolder(url: root.appending(path: id.description))
      try FileManager.default.createDirectory(at: folder.url, withIntermediateDirectories: true)
      await engine.drop(try LiveSession(id: id, folder: folder, secrets: [:]))
      ids.append(id)
    }

    #expect(await engine.started.endedCount == Engine.StartedSessions.endedLimit)
    #expect(await engine.started[ids[0]] == nil)
    #expect(await engine.started[ids[ids.count - 1]] != nil)
  }

  @Test func anEndedSessionsEventsAreReplayedFromItsLog() async throws {
    // A build that fails leaves no run in the index: the replay can't come from there.
    let failure = CrampetError(code: .buildFailed, message: "App didn't build")
    let (engine, _, project) = try await Self.setUp(buildFailure: failure)
    let handle = try await engine.startRun(project, RunRequest(device: FakeLifecycle.id))
    let live = try await Self.collect(engine.events(handle.session))
    #expect(await !engine.started.isRunningAny)

    let replayed = try await Self.collect(engine.events(handle.session))
    let fromThird = try await Self.collect(engine.events(handle.session, from: 3))

    #expect(replayed == live)
    #expect(replayed == (try EventLog<SessionEvent>.entries(at: handle.folder.events)))
    #expect(replayed.last?.event == .stateChanged(state: .error, error: failure))
    #expect(fromThird == Array(live.dropFirst(2)))
    // Not in the index either, so only the engine knows its folder.
    _ = try await engine.evidence(of: handle.session)
  }

  // MARK: Cancelling

  @Test(.timeLimit(.minutes(1)))
  func cancellingMidStepStopsTheDriverAndEndsTheRunCancelled() async throws {
    let (engine, platform, project) = try await Self.setUp(ui: HangingDriver())
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))

    var entries: [SessionEntry] = []
    for try await entry in await engine.events(handle.session) {
      entries.append(entry)
      if case .runStepStarted = entry.event { await engine.cancel(handle.session) }
    }

    #expect(entries.last?.event == .stateChanged(state: .cancelled, error: nil))
    #expect(!entries.contains { $0.event.summary.hasPrefix("finished") })
    #expect(platform.log.contains("stopDriver"))
    let runs = SQLiteRunRepository(store: try await engine.index())
    let run = try #require(try await runs.run(handle.run))
    #expect(run.status == .cancelled)
    #expect(run.finishedAt == entries.last?.at)
    #expect(try await runs.results(in: handle.run).isEmpty)
  }

  @Test func cancellingAnEndedSessionChangesNothing() async throws {
    let (engine, _, project) = try await Self.setUp()
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))
    let entries = try await Self.collect(engine.events(handle.session))

    #expect(await !engine.started.isRunningAny)

    await engine.cancel(handle.session)

    #expect(try await Self.collect(engine.events(handle.session)) == entries)
  }
}

// MARK: - Fixtures

extension EngineRunTests {
  /// Home, with a button to the next screen, then the next screen.
  static let screens: [[ScriptedDriver.Element]] = [
    [
      .init(.staticText, "StaticText", identifier: "home.title", label: "Home"),
      .init(.button, "Button", identifier: "home.next", label: "Next"),
    ],
    [.init(.staticText, "StaticText", identifier: "next.title", label: "Next screen")],
  ]

  @Test func aRunWarnsAboutTheFlowsItsFlowsCall() async throws {
    let (engine, _, project) = try await Self.setUp(extraFlows: [
      "e/caller.flow.yaml": """
      crampet: 0
      id: e.caller
      name: Caller
      intent: Go to the next screen through Home
      steps:
        - id: s1
          intent: Go through Home
          runFlow: { ref: a.home }

      """
    ])

    let handle = try await engine.startRun(
      project, RunRequest(flows: ["e.caller"], device: FakeLifecycle.id))
    let entries = try await Self.collect(engine.events(handle.session))

    // `e.caller` passes the lint by calling `a.home`, so `a.home`'s own warning has to show (O9).
    #expect(
      entries.map(\.event.summary).filter { $0.hasPrefix("warning") } == [
        """
        warning a/home.flow.yaml: Nothing is asserted after `s2`, the last action: the flow \
        passes whatever it did
        """
      ])
  }

  static let flows = [
    "a/home.flow.yaml": """
    crampet: 0
    id: a.home
    name: Home
    intent: Go from Home to the next screen
    steps:
      - id: s1
        intent: Home shows its title
        assertVisible:
          selector: { id: "home.title" }
      - id: s2
        intent: Go to the next screen
        tapOn:
          selector: { id: "home.next" }

    """,
    "b/next.flow.yaml": flow("b.next", step: #"assertVisible: { selector: { id: "next.title" } }"#),
    "c/missing.flow.yaml": flow(
      "c.missing", step: #"assertVisible: { selector: { id: "nowhere" } }"#),
    "d/staging.flow.yaml": flow(
      "d.staging", step: #"assertVisible: { selector: { text: "4321" } }"#, env: "staging"),
  ]

  /// A flow of one step that waits 200 ms at most.
  static func flow(_ id: String, step: String, env: String? = nil) -> String {
    """
    crampet: 0
    id: \(id)
    name: \(id)
    intent: Check \(id)
    \(env.map { "env: [\($0)]\n" } ?? "")steps:
      - id: s1
        intent: Check it
        \(step)
        timeoutMs: 200

    """
  }

  static func setUp(
    ui: (any UIDriver)? = nil, buildFailure: CrampetError? = nil, gated: Bool = false,
    staging: String? = nil, extraFlows: [String: String] = [:], typed: String? = nil
  ) async throws -> (Engine, FakePlatform, Project) {
    let platform = FakePlatform(
      ui: ui ?? ScriptedDriver(screens: screens), buildFailure: buildFailure, gated: gated,
      typed: typed)
    let engine = try TestProjects.engine(adapters: platform.adapters)
    let root = try TestProjects.project(
      staging: staging, flows: flows.merging(extraFlows) { $1 })
    return (engine, platform, try await engine.openProject(at: root))
  }

  static func collect(_ stream: AsyncThrowingStream<SessionEntry, any Error>) async throws
    -> [SessionEntry]
  {
    var entries: [SessionEntry] = []
    for try await entry in stream { entries.append(entry) }
    return entries
  }
}

/// A driver whose screen never comes: a step waits until it's cancelled.
struct HangingDriver: ScreenOnlyDriver {
  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot
  {
    try await Task.sleep(for: .seconds(3600))
    throw CancellationError()
  }

  func act(
    _ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration
  ) async throws -> ActionOutcome {
    throw CancellationError()
  }

  func hideKeyboard(in appID: String) async throws {}
}

extension SessionEvent {
  /// One line per event, for comparing a session's events at a glance.
  fileprivate var summary: String {
    switch self {
    case .stateChanged(let state, let error):
      "state \(state.rawValue)" + (error.map { " \($0.code.rawValue)" } ?? "")
    case .runStarted(_, _, let setup, let flows):
      """
      runStarted \(setup.deviceName) \(setup.osName) \(setup.osVersion) \(setup.locale) \
      \(setup.build ?? "-") [\(flows.map(\.id.rawValue).joined(separator: ", "))]
      """
    case .runSelected(let flows, let skipped):
      """
      selected [\(flows.map(\.rawValue).joined(separator: ", "))] \
      skipped [\(skipped.map { "\($0.flowID) (\($0.environments.listed))" }.joined(separator: ", "))]
      """
    case .runFlowStarted(let id): "flow \(id)"
    case .runStepStarted(let path, let flowID, _): "step \(flowID) \(path)"
    case .runStepResult(let step): "result \(step.flowID) \(step.path) \(step.status.rawValue)"
    case .artifactCreated(let path): "artifact \(path)"
    case .runFlowFinished(let result): "finished \(result.flowID) \(result.status.rawValue)"
    case .log(let level, let message): "\(level.rawValue) \(message)"
    default: "\(self)"
    }
  }
}
