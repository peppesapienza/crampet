import CrampetDevice
import CrampetEngine
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetExecution

/// Browsing and editing a project's flows through Engine, as the app's Flows screen does (#42).
struct EngineFlowTests {
  static let flows = [
    "auth/sign-in.flow.yaml": EngineProjectTests.signIn,
    "settings.flow.yaml": EngineProjectTests.settings,
  ]

  @Test func allFlowsHaveTheirSteps() async throws {
    let engine = try TestProjects.engine()
    let project = try await engine.openProject(at: TestProjects.project(flows: Self.flows))

    let flows = try await engine.allFlows(project)

    #expect(flows.map(\.id) == ["account.settings", "auth.sign-in"])
    #expect(flows.map(\.steps.count) == [1, 1])
    #expect(flows[1].tags == ["auth", "smoke"])
    #expect(
      engine.flowsFolder(of: project).path(percentEncoded: false)
        == project.root.appending(path: ".crampet/flows/").path(percentEncoded: false))
  }

  @Test func savingWritesTheCanonicalTextToTheFlowsFile() async throws {
    let root = try TestProjects.project(flows: Self.flows)
    let engine = try TestProjects.engine()
    let project = try await engine.openProject(at: root)
    let edited = EngineProjectTests.signIn.replacing("tags: [auth, smoke]", with: "tags: [auth]")
    // Not canonical: a comment and a block-style list.
    let loose = edited.replacing("tags: [auth]", with: "# edited\ntags:\n  - auth")

    let saved = try await engine.saveFlow(yaml: loose, replacing: "auth.sign-in", in: project)

    #expect(saved.tags == ["auth"])
    let file = root.appending(path: ".crampet/flows/auth/sign-in.flow.yaml")
    #expect(
      try String(contentsOf: file, encoding: .utf8)
        == edited.replacing("[auth, smoke]", with: "[auth]"))
    #expect(try await engine.allFlows(project).last == saved)
  }

  @Test func aFlowThatDoesntReadIsNotSaved() async throws {
    let root = try TestProjects.project(flows: Self.flows)
    let engine = try TestProjects.engine()
    let project = try await engine.openProject(at: root)
    let file = root.appending(path: ".crampet/flows/auth/sign-in.flow.yaml")

    let error = await #expect(throws: CrampetError.self) {
      try await engine.saveFlow(
        yaml: EngineProjectTests.signIn.replacing("tapOn:", with: "tapOnn:"), in: project)
    }

    #expect(error?.code == .flowInvalid)
    #expect(try String(contentsOf: file, encoding: .utf8) == EngineProjectTests.signIn)
  }

  @Test func theIdOfAFlowBeingEditedCantChange() async throws {
    let engine = try TestProjects.engine()
    let project = try await engine.openProject(at: TestProjects.project(flows: Self.flows))
    let renamed = EngineProjectTests.signIn.replacing("id: auth.sign-in", with: "id: auth.log-in")

    let error = await #expect(throws: CrampetError.self) {
      try await engine.checkFlow(yaml: renamed, replacing: "auth.sign-in", in: project)
    }

    #expect(error?.code == .flowInvalid)
    #expect(try await engine.allFlows(project).map(\.id) == ["account.settings", "auth.sign-in"])
  }

  @Test func aCallToAMissingFlowIsRefused() async throws {
    let engine = try TestProjects.engine()
    let project = try await engine.openProject(at: TestProjects.project(flows: Self.flows))
    let dangling = EngineProjectTests.settings.replacing(
      "ref: auth.sign-in", with: "ref: auth.nope")

    let error = await #expect(throws: CrampetError.self) {
      try await engine.checkFlow(yaml: dangling, replacing: "account.settings", in: project)
    }

    #expect(error?.code == .flowInvalid)
  }

  @Test func lastResultsAreTheLatestPerFlow() async throws {
    let store = try TestProjects.folder()
    let engine = try TestProjects.engine(store: store)
    let project = try await engine.openProject(at: TestProjects.project(flows: Self.flows))
    let runs = SQLiteRunRepository(
      store: try IndexStore(at: store.appending(path: "crampet.sqlite")))
    let start = Date(timeIntervalSince1970: 1_791_900_000)
    let run = try await Self.start(runs, in: project.id, at: start)
    let later = try await Self.start(runs, in: project.id, at: start + 600)
    let texts: [FlowID: String] = ["auth.sign-in": "a: 1\n"]
    try await runs.append(
      Self.result("auth.sign-in", .failed), flows: texts, finishedAt: start + 10, to: run.id)
    try await runs.append(
      Self.result("auth.sign-in", .passed), flows: texts, finishedAt: start + 610, to: later.id)

    let last = try await engine.lastResults(of: project)

    #expect(last.keys.sorted() == ["auth.sign-in"])
    #expect(last["auth.sign-in"]?.status == .passed)
    #expect(last["auth.sign-in"]?.runID == later.id)
  }

  private static func start(_ runs: SQLiteRunRepository, in project: ProjectID, at date: Date)
    async throws -> Run
  {
    let run = Run(
      projectID: project, sessionID: SessionID(),
      setup: Run.Setup(
        platform: .ios, deviceName: "iPhone 17", osName: "iOS", osVersion: OSVersion([27, 0]),
        locale: .standard, build: nil, revision: nil, trigger: .app, environment: nil,
        healMode: .off),
      startedAt: date)
    try await runs.insert(run)
    return run
  }

  private static func result(_ flow: FlowID, _ status: RunResult.Status) -> RunResult {
    RunResult(
      flowID: flow, status: status, duration: .seconds(1), steps: [], divergence: nil)
  }
}
