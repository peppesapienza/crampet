import CrampetDevice
import CrampetDeviceTestSupport
import CrampetExecution
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetEngine

/// Past sessions: the project's list from the index, and following one by id from its folder,
/// as an engine that didn't run it (a relaunched app) does.
struct EngineSessionTests {
  @Test func listsTheProjectsSessionsNewestFirst() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let first = try await engine.startRun(
      project, RunRequest(flows: ["a.home"], device: FakeLifecycle.id))
    _ = try await EngineRunTests.collect(engine.events(first.session))
    let second = try await engine.startRun(
      project, RunRequest(flows: ["c.missing"], device: FakeLifecycle.id))
    let logged = try await EngineRunTests.collect(engine.events(second.session))

    let sessions = try await engine.sessions(of: project)

    #expect(sessions.map(\.id) == [second.session, first.session])
    #expect(sessions.map(\.run) == [second.run, first.run])
    #expect(sessions.allSatisfy { $0.kind == .run && $0.state == .completed })
    #expect(sessions[0].flows == [SessionSummary.Flow(id: "c.missing", status: .failed)])
    #expect(sessions[1].flows == [SessionSummary.Flow(id: "a.home", status: .passed)])
    let started = logged.first { entry in
      if case .runStarted = entry.event { true } else { false }
    }
    #expect(sessions[0].startedAt == started?.at)
    #expect(sessions[0].endedAt == logged.last?.at)
    #expect(try await engine.sessions(of: project, limit: 1).map(\.id) == [second.session])
  }

  @Test func aProjectWithoutRunsHasNoSessions() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()

    #expect(try await engine.sessions(of: project).isEmpty)
  }

  @Test func aPastSessionIsFollowedFromItsFolderByAnotherEngine() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))
    let all = try await EngineRunTests.collect(engine.events(handle.session))
    let relaunched = try TestProjects.engine(store: engine.configuration.store)

    let replayed = try await EngineRunTests.collect(relaunched.events(handle.session))
    let rest = try await EngineRunTests.collect(relaunched.events(handle.session, from: 4))

    #expect(replayed == all)
    #expect(rest == Array(all.dropFirst(3)))
    #expect(try await relaunched.sessions(of: project).map(\.id) == [handle.session])
  }

  @Test(.timeLimit(.minutes(1)))
  func aSessionStillRunningElsewhereIsFollowedToItsEnd() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))
    let all = try await EngineRunTests.collect(engine.events(handle.session))
    let relaunched = try TestProjects.engine(store: engine.configuration.store)
    // Another process is mid-run: its log lacks the terminal entry for now.
    let log = try String(contentsOf: handle.folder.events, encoding: .utf8)
    let lines = log.split(separator: "\n", omittingEmptySubsequences: true)
    try Data((lines.dropLast().joined(separator: "\n") + "\n").utf8).write(to: handle.folder.events)
    let writer = try SessionLock(at: SessionFolder(url: handle.folder.url).lock)

    let following = Task { try await EngineRunTests.collect(relaunched.events(handle.session)) }
    try await Task.sleep(for: .milliseconds(700))
    try Data(log.utf8).write(to: handle.folder.events)
    writer.release()

    #expect(try await following.value == all)
  }

  @Test func aRunWhoseLogIsOutsideTheStoreIsNotListed() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let handle = try await engine.startRun(
      project,
      RunRequest(
        flows: ["b.next"], device: FakeLifecycle.id, artifactsDirectory: try TestProjects.folder()))
    _ = try await EngineRunTests.collect(engine.events(handle.session))

    #expect(try await engine.sessions(of: project).isEmpty)
  }

  @Test func aSessionTheIndexDoesntKnowHasNoEvents() async throws {
    let engine = try TestProjects.engine()

    let error = await #expect(throws: CrampetError.self) {
      try await EngineRunTests.collect(engine.events(SessionID()))
    }

    #expect(error?.code == .invalidArguments)
  }

  @Test func aSessionWhoseFolderIsGoneFailsToBeRead() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))
    _ = try await EngineRunTests.collect(engine.events(handle.session))
    let relaunched = try TestProjects.engine(store: engine.configuration.store)
    try FileManager.default.removeItem(at: handle.folder.url)

    let error = await #expect(throws: CrampetError.self) {
      try await EngineRunTests.collect(relaunched.events(handle.session))
    }

    #expect(error?.code == .storageFailed)
  }

  // MARK: Evidence (D26, D30)

  @Test func listsASessionsEvidenceLiveAndFromItsFolder() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["a.home"], device: FakeLifecycle.id))
    _ = try await EngineRunTests.collect(engine.events(handle.session))
    let relaunched = try TestProjects.engine(store: engine.configuration.store)

    let evidence = try await engine.evidence(of: handle.session)

    // The fake driver writes no `driver.log`.
    #expect(
      evidence.files.map(\.path) == ["a.home/001-s1.snapshot.json", "a.home/002-s2.snapshot.json"])
    #expect(evidence.files.allSatisfy { $0.bytes > 0 })
    #expect(try await relaunched.evidence(of: handle.session) == evidence)
    let snapshot = try Engine.snapshot(at: evidence.files[0].url)
    #expect(snapshot.appID.isEmpty == false)
  }

  @Test func anUnknownSessionHasNoEvidence() async throws {
    let engine = try TestProjects.engine()

    await #expect(throws: CrampetError.self) { try await engine.evidence(of: SessionID()) }
  }

  @Test func findsTheStepInTheLastRunThatPassedTheFlowBefore() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let first = try await engine.startRun(
      project, RunRequest(flows: ["a.home"], device: FakeLifecycle.id))
    _ = try await EngineRunTests.collect(engine.events(first.session))
    let second = try await engine.startRun(
      project, RunRequest(flows: ["a.home"], device: FakeLifecycle.id))
    _ = try await EngineRunTests.collect(engine.events(second.session))

    let green = try await engine.lastGreenEvidence(
      of: "a.home", at: StepPath(rawValue: "s2"), comparedWith: second.session)
    let none = try await engine.lastGreenEvidence(
      of: "a.home", at: StepPath(rawValue: "s2"), comparedWith: first.session)
    let noStep = try await engine.lastGreenEvidence(
      of: "a.home", at: StepPath(rawValue: "s9"), comparedWith: second.session)

    #expect(green?.session == first.session)
    #expect(green?.run == first.run)
    #expect(green?.snapshot.path == "a.home/002-s2.snapshot.json")
    #expect(none == nil)
    #expect(noStep == nil)
  }

  // MARK: A session whose process died (ADR-0016)

  @Test func aRunningSessionHoldsItsLockUntilItEnds() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp(ui: HangingDriver())
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))
    var midRun: [SessionState] = []

    for try await entry in await engine.events(handle.session) {
      if case .runStepStarted = entry.event {
        midRun = try await engine.sessions(of: project).map(\.state)
        await engine.cancel(handle.session)
      }
    }

    #expect(midRun == [.executing])
    #expect(try await engine.sessions(of: project).map(\.state) == [.cancelled])
    #expect(await settledProbe(at: SessionFolder(url: handle.folder.url).lock) == .free)
  }

  @Test func aSessionWhoseWriterIsGoneIsListedAbandoned() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let orphan = try await Orphan.make(in: engine, of: project, locked: .released)

    let sessions = try await engine.sessions(of: project)

    #expect(sessions.map(\.id) == [orphan.session])
    #expect(sessions.map(\.state) == [.abandoned])
    #expect(sessions[0].run == orphan.run)
    #expect(sessions[0].endedAt == orphan.lastWrite)
    // The log and the index are as the dead process left them.
    #expect(try Engine.recordedEvents(inSession: orphan.folder.url).count == orphan.entries)
    let row = try await SQLiteRunRepository(store: engine.index()).run(orphan.run)
    #expect(row?.status == .running)
  }

  @Test func aSessionWhoseWriterHoldsItsLockIsStillExecuting() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let orphan = try await Orphan.make(in: engine, of: project, locked: .held)

    let sessions = try await engine.sessions(of: project)

    #expect(sessions.map(\.state) == [.executing])
    #expect(sessions[0].endedAt == nil)
    orphan.writer?.release()
  }

  @Test func aSessionWithoutALockIsAbandonedOnceItsLogIsAnHourQuiet() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let orphan = try await Orphan.make(in: engine, of: project, locked: .never)
    func listed(writtenAgo age: TimeInterval) async throws -> SessionSummary {
      try FileManager.default.setAttributes(
        [.modificationDate: Date.now - age],
        ofItemAtPath: orphan.folder.events.path(percentEncoded: false))
      return try await engine.sessions(of: project)[0]
    }

    #expect(try await listed(writtenAgo: 60).state == .executing)
    let quiet = try await listed(writtenAgo: 2 * 3600)
    #expect(quiet.state == .abandoned)
    #expect(quiet.endedAt.map { abs($0.timeIntervalSinceNow + 2 * 3600) < 60 } == true)
  }

  @Test(.timeLimit(.minutes(1)))
  func followingAnAbandonedSessionEndsWithAnAbandonedEntryThatIsNotLogged() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let orphan = try await Orphan.make(in: engine, of: project, locked: .released)
    let logged = try Engine.recordedEvents(inSession: orphan.folder.url)

    let followed = try await EngineRunTests.collect(engine.events(orphan.session))
    let last = try #require(followed.last)

    #expect(Array(followed.dropLast()) == logged)
    #expect(last.event == .stateChanged(state: .abandoned, error: nil))
    #expect(last.seq == logged.count + 1)
    #expect(last.at == orphan.lastWrite)
    #expect(try Engine.recordedEvents(inSession: orphan.folder.url) == logged)
    // From the end of the log, all that is left is the end.
    let rest = try await EngineRunTests.collect(engine.events(orphan.session, from: last.seq))
    #expect(rest == [last])
    var progress = RunProgress()
    for entry in followed { progress.apply(entry) }
    #expect(progress.state == .abandoned)
    #expect(progress.endedAt == orphan.lastWrite)
    #expect(progress.outcome == .error)
  }

  @Test func aSessionTheIndexSaysEndedIsNotAbandonedForHavingNoWriter() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let orphan = try await Orphan.make(in: engine, of: project, locked: .released)
    // It ended after the first read of the index, as far as a lister can tell.
    try await SQLiteRunRepository(store: engine.index()).finish(
      orphan.run, status: .completed, at: orphan.lastWrite)

    #expect(try await engine.sessions(of: project).map(\.state) == [.completed])
  }

  @Test func aLogIsBeingWrittenWhileItsLockIsHeld() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let held = try await Orphan.make(in: engine, of: project, locked: .held)
    let gone = try await Orphan.make(in: engine, of: project, locked: .released)

    #expect(Engine.isWriting(inSession: held.folder.url))
    #expect(!Engine.isWriting(inSession: gone.folder.url))
    held.writer?.release()
    #expect(await settledProbe(at: held.folder.lock) == .free)
    #expect(!Engine.isWriting(inSession: held.folder.url))
  }

  @Test func anEndedSessionIsNotAbandonedForHavingNoWriter() async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))
    let all = try await EngineRunTests.collect(engine.events(handle.session))
    let relaunched = try TestProjects.engine(store: engine.configuration.store)

    #expect(await settledProbe(at: SessionFolder(url: handle.folder.url).lock) == .free)
    #expect(try await relaunched.sessions(of: project).map(\.state) == [.completed])
    #expect(try await EngineRunTests.collect(relaunched.events(handle.session)) == all)
  }
}

/// A session the way a killed process leaves it: a run in the index and a log that stops mid-step,
/// with its lock held by someone, released, or never taken.
private struct Orphan {
  enum Lock {
    case held, released, never
  }

  let session: SessionID
  let run: RunID
  let folder: SessionFolder
  let entries: Int
  let lastWrite: Date
  let writer: SessionLock?

  static func make(in engine: Engine, of project: Project, locked: Lock) async throws -> Self {
    let (session, run) = (SessionID(), RunID())
    let folder = SessionStore(location: engine.configuration.store).folder(
      for: session, of: project.id)
    let (setup, started) = (SessionEventTests.setup, SessionEventTests.start)
    let writer = locked == .never ? nil : try SessionLock(at: folder.lock)
    let log = try EventLog<SessionEvent>(at: folder.events)
    let events: [SessionEvent] = [
      .stateChanged(state: .queued, error: nil),
      .stateChanged(state: .building, error: nil),
      .stateChanged(state: .preparingDevice, error: nil),
      .runStarted(runID: run, projectID: project.id, setup: setup, flows: []),
      .stateChanged(state: .executing, error: nil),
      .runFlowStarted(flowID: "b.next"),
      .runStepStarted(path: StepPath(rawValue: "s1"), flowID: "b.next", intent: "Tap Next"),
    ]
    for event in events { try await log.append(event, at: started) }
    try await log.close()
    try await SQLiteRunRepository(store: engine.index()).insert(
      Run(id: run, projectID: project.id, sessionID: session, setup: setup, startedAt: started))
    if locked == .released {
      writer?.release()
      _ = await settledProbe(at: folder.lock)
    }
    let attributes = try FileManager.default.attributesOfItem(
      atPath: folder.events.path(percentEncoded: false))
    return Orphan(
      session: session, run: run, folder: folder, entries: events.count,
      lastWrite: try #require(attributes[.modificationDate] as? Date),
      writer: locked == .held ? writer : nil)
  }
}
