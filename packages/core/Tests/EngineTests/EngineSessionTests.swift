import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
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

    let following = Task { try await EngineRunTests.collect(relaunched.events(handle.session)) }
    try await Task.sleep(for: .milliseconds(700))
    try Data(log.utf8).write(to: handle.folder.events)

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
}
