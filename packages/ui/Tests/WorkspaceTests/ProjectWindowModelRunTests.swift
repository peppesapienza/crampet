import CrampetDevice
import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetWorkspace

@MainActor
struct ProjectWindowModelRunTests {
  @Test func aStartedRunIsShownAndMayBeCancelled() async throws {
    let services = FakeServices()
    let model = ProjectWindowModel(checkout: .fake, services: services)
    await model.open()

    await model.startRun()

    #expect(model.route == .session(services.session))
    #expect(model.canCancel)
    #expect(await services.listings == 2)

    await model.cancelRun()

    #expect(await services.cancelled == [services.session])
  }

  @Test func aSessionThisWindowDidntStartIsntCancelled() async throws {
    let services = FakeServices()
    let model = ProjectWindowModel(checkout: .fake, services: services)
    await model.open()
    model.route = .session(SessionID())

    #expect(!model.canCancel)
    await model.cancelRun()

    #expect(await services.cancelled.isEmpty)
  }

  @Test func cancellingOffASessionPageDoesNothing() async throws {
    let services = FakeServices()
    let model = ProjectWindowModel(checkout: .fake, services: services)
    await model.open()
    await model.startRun()
    model.route = .runs

    #expect(!model.canCancel)
    await model.cancelRun()

    #expect(await services.cancelled.isEmpty)
  }

  @Test func theAuthorScreensSessionStartsOnTheToolbarsDeviceAndMayBeCancelled() async throws {
    let services = FakeServices()
    let model = ProjectWindowModel(checkout: .fake, services: services)
    await model.open()
    #expect(model.authoring.environment == "local")

    model.newFlow()
    #expect(model.route == .author)
    #expect(!model.canCancel)
    model.authoring.intent = "Tap Continue"
    await model.startAuthoring()

    #expect(model.authoring.session == services.session)
    #expect(model.canCancel)
    await model.cancelRun()
    #expect(await services.cancelled == [services.session])
  }

  @Test func theEvidenceFollowsTheSessionOnScreen() async throws {
    let model = ProjectWindowModel(checkout: .fake, services: FakeServices())
    let first = SessionID()
    let second = SessionID()

    model.route = .session(first)
    let shown = try #require(model.evidence)
    model.sessionTab = .evidence
    model.route = .session(first)
    #expect(model.evidence === shown)
    model.route = .session(second)
    #expect(model.evidence?.session == second)
    #expect(model.sessionTab == .evidence)
    model.route = .runs
    #expect(model.evidence == nil)
  }

  @Test func aRunThatDoesntStartStaysOnTheScreen() async throws {
    let services = FakeServices()
    await services.failLaunch()
    let model = ProjectWindowModel(checkout: .fake, services: services)
    await model.open()
    model.route = .runs

    await model.startRun()

    #expect(model.route == .runs)
    #expect(!model.canCancel)
    #expect(model.runSetup.startFailure != nil)
  }
}

/// The Agents screen's roles, saved through the window's model (#197).
@MainActor
struct ProjectWindowModelAgentTests {
  @Test func aRolesModelIsSavedAndTheNewConfigKept() async throws {
    let model = ProjectWindowModel(checkout: .fake, services: FakeServices())
    await model.open()

    await model.setAgent(.planner, program: nil, model: "opus")

    #expect(model.project?.config.agents[.planner].model == "opus")
    #expect(model.agentRoleFailure == nil)
  }

  @Test func twoQuickChangesBothLand() async throws {
    let model = ProjectWindowModel(checkout: .fake, services: FakeServices())
    await model.open()

    async let planner: Void = model.setAgent(.planner, program: nil, model: "opus")
    async let driving: Void = model.setAgent(.operator, program: nil, model: "haiku")
    _ = await (planner, driving)

    #expect(model.project?.config.agents[.planner].model == "opus")
    #expect(model.project?.config.agents[.operator].model == "haiku")
  }
}

extension CheckoutReference {
  fileprivate static let fake = CheckoutReference(folder: URL(filePath: "/work/app"))
}

private actor FakeServices: ProjectServices {
  nonisolated let session = SessionID()
  private(set) var cancelled: [SessionID] = []
  private(set) var listings = 0
  private var launchFails = false

  func failLaunch() { launchFails = true }

  func openProject(at folder: URL) async throws -> Project {
    try Project(
      root: folder,
      config: ProjectConfig(
        id: "3F2504E0-4F89-41D3-9A0C-0305E82C3301",
        targets: .init(
          ios: .init(
            container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example.app")),
        device: .init(ios: .init(model: "iPhone 17")),
        environments: ["local": try ProjectConfig.Environment()]))
  }

  func launch(_ project: Project, _ request: RunRequest) async throws -> SessionID {
    if launchFails { throw CrampetError(code: .invalidArguments, message: "No value for X") }
    return session
  }

  func cancel(_ session: SessionID) async { cancelled.append(session) }

  func startAuthoringSession(_ project: Project, _ request: AuthoringRequest) async throws
    -> SessionID
  { session }

  func reply(_ session: SessionID, _ reply: AuthoringReply) async throws {}
  func simulators() async throws -> [DeviceInfo] { [] }

  func sessions(of project: Project, limit: Int) async throws -> [SessionSummary] {
    listings += 1
    return []
  }

  func allFlows(_ project: Project) async throws -> [Flow] { [] }
  nonisolated func flowsFolder(of project: Project) -> URL { project.root }
  func lastResults(of project: Project) async throws -> [FlowID: RecordedResult] { [:] }

  func checkFlow(yaml: String, replacing id: FlowID?, in project: Project) async throws -> Flow {
    throw CrampetError(code: .flowInvalid, message: "unused")
  }

  func saveFlow(yaml: String, replacing id: FlowID?, in project: Project) async throws -> Flow {
    throw CrampetError(code: .flowInvalid, message: "unused")
  }

  func events(_ session: SessionID, from seq: Int) async
    -> AsyncThrowingStream<SessionEntry, any Error>
  { AsyncThrowingStream { $0.finish() } }

  func evidence(of session: SessionID) async throws -> SessionEvidence {
    SessionEvidence(files: [])
  }

  func snapshot(at url: URL) async throws -> Snapshot {
    throw CrampetError(code: .storageFailed, message: "unused")
  }

  func lastGreenEvidence(
    of flow: FlowID, at step: StepPath, comparedWith session: SessionID
  ) async throws -> LastGreenEvidence? { nil }

  func frames(of session: SessionID, scale: Double) async throws
    -> any (AsyncSequence<DeviceFrame, any Error> & Sendable)
  { AsyncThrowingStream<DeviceFrame, any Error> { $0.finish() } }

  /// `crampet.yaml` as the last save left it.
  private var savedConfig: ProjectConfig?

  /// Reads the file, takes a while, then writes it, as Engine's does.
  func setAgent(
    _ role: ProjectConfig.AgentRole, program: ProjectConfig.AgentProgram?, model: String?,
    in project: Project
  ) async throws -> Project {
    let current = savedConfig ?? project.config
    try await Task.sleep(for: .milliseconds(20))
    let config = current.replacing(
      agents: current.agents.setting(role, program: program, model: model))
    savedConfig = config
    return Project(root: project.root, config: config)
  }

  // Sign-in: the preview's, unused here.
  func agentSignIn(reusing previous: AgentSignIn?, refreshingShell: Bool) async -> AgentSignIn {
    await PreviewAgentAccess().agentSignIn(reusing: previous, refreshingShell: refreshingShell)
  }
  nonisolated var isolatedClaudeConfigDirectory: URL { URL(filePath: "/tmp/agents") }
  func saveAPIKey(_ key: String) async throws {}
  func removeAPIKey() async throws {}
  func setClaudePath(_ path: URL?) async throws {}
  func setClaudeConfigDirectory(_ directory: URL?) async throws {}
  func setAgentVariable(name: String, value: String, isSecret: Bool) async throws {}
  func removeAgentVariable(named name: String) async throws {}
  func claudeLoginCommand() async throws -> String { "claude auth login" }
  func signInWithClaude() async throws {}
  func signOutOfClaude() async throws {}
  func testAgentSignIn() async throws {}
}
