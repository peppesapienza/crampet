import CrampetDevice
import CrampetEngine
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetWorkspace

/// The Author screen's model on a fake engine: what it asks to start, the replies its buttons
/// send, and following the recorded session.
@MainActor
struct AuthoringModelTests {
  let control = FakeAuthoring()

  func model(replaying fixture: String = "authored-flow") async throws -> AuthoringModel {
    let model = AuthoringModel(
      control: control,
      sessions: SessionReplay.fixture(fixture, as: control.session))
    model.open(try Self.project(environments: ["staging"]))
    return model
  }

  @Test func theOnlyEnvironmentIsPicked() async throws {
    let model = try await model()
    #expect(model.environments == ["staging"])
    #expect(model.environment == "staging")
    model.open(try Self.project(environments: ["local", "staging"]))
    #expect(model.environment == "staging")
    model.open(try Self.project(environments: ["local", "prod"]))
    #expect(model.environment == nil)
  }

  @Test func startsTheIntentInTheEnvironmentOnTheDevice() async throws {
    let model = try await model()
    #expect(!model.canStart)
    model.intent = "  Continue past the welcome \n"
    #expect(model.canStart)
    await model.start(device: DeviceID(rawValue: "SIM-1"))
    #expect(model.session == control.session)
    #expect(!model.canStart)
    let request = try #require(await control.requests.first)
    #expect(request.intent == "Continue past the welcome")
    #expect(request.environment == "staging")
    #expect(request.device == DeviceID(rawValue: "SIM-1"))
  }

  @Test func aStartThatFailsShowsWhy() async throws {
    let model = try await model()
    await control.failStart()
    model.intent = "Tap"
    await model.start(device: nil)
    #expect(model.session == nil)
    #expect(model.failure?.code == .agentBackendUnavailable)
  }

  @Test func followsTheSessionToItsEnd() async throws {
    let model = try await model()
    model.intent = "Continue past the welcome"
    await model.start(device: nil)
    await model.follow()
    #expect(model.state.phase == .done)
    #expect(model.state.lastSeq == 54)
    #expect(!model.canCancel)
    #expect(model.streamFailure == nil)
  }

  @Test func theScreensAreFoundAmongTheSessionsFiles() async throws {
    let folder = URL(filePath: "/sessions/x")
    let model = AuthoringModel(
      control: control, sessions: SessionReplay.fixture("authored-flow", as: control.session),
      evidence: PreviewEvidence(
        folder: folder, files: [("walk~screens/001.jpg", 10), ("driver.log", 5)]))
    model.open(try Self.project(environments: ["staging"]))
    model.intent = "Continue past the welcome"
    await model.start(device: nil)
    await model.follow()
    await model.findScreens()
    // The second isn't among the files yet: it waits for the next read.
    #expect(
      model.screens == [
        "walk~screens/001.jpg": folder.appending(path: "artifacts/walk~screens/001.jpg")
      ])
  }

  @Test func aPlanTheSessionHasntProposedIsSentAsAnEdit() async throws {
    let model = try await model()
    model.intent = "Tap"
    await model.start(device: nil)
    await model.approve(AuthoringViewState.Plan(intents: ["Tap"]))
    #expect(
      await control.replies == [.editPlan(AuthoringViewState.Plan(intents: ["Tap"])), .approvePlan])
  }

  @Test func anEditedPlanIsSentBeforeItsApproval() async throws {
    let model = try await model()
    model.intent = "Continue past the welcome"
    await model.start(device: nil)
    await model.follow()
    // The session's last plan, unchanged, is approved without an edit.
    let plan = try #require(model.state.plan)
    await model.approve(plan)
    #expect(await control.replies == [.approvePlan])
  }

  @Test func aRefusedReplyShowsWhy() async throws {
    let model = try await model()
    model.intent = "Tap"
    await model.start(device: nil)
    await control.refuseReplies()
    await model.reply(.approveRecording)
    #expect(model.failure?.code == .invalidArguments)
    #expect(!model.isReplying)
  }

  @Test func cancelsALiveSessionOnly() async throws {
    let model = try await model()
    await model.cancel()
    #expect(await control.cancelled.isEmpty)
    model.intent = "Tap"
    await model.start(device: nil)
    #expect(model.canCancel)
    await model.cancel()
    #expect(await control.cancelled == [control.session])
  }

  @Test func resetClearsAnEndedSessionOnly() async throws {
    let model = try await model()
    model.intent = "Continue past the welcome"
    await model.start(device: nil)
    model.reset()
    #expect(model.session == control.session)
    await model.follow()
    model.reset()
    #expect(model.session == nil)
    #expect(model.intent.isEmpty)
    #expect(model.environment == "staging")
    #expect(model.state == AuthoringViewState())
  }

  static func project(environments: [String]) throws -> Project {
    var declared: [String: ProjectConfig.Environment] = [:]
    for name in environments { declared[name] = try ProjectConfig.Environment() }
    return try Project(
      root: URL(filePath: "/work/app"),
      config: ProjectConfig(
        id: "3F2504E0-4F89-41D3-9A0C-0305E82C3301",
        targets: .init(
          ios: .init(
            container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example.app")),
        device: .init(ios: .init(model: "iPhone 17")),
        environments: declared))
  }
}

actor FakeAuthoring: AuthoringSessions {
  nonisolated let session = SessionID()
  private(set) var requests: [AuthoringRequest] = []
  private(set) var replies: [AuthoringReply] = []
  private(set) var cancelled: [SessionID] = []
  private var startFails = false
  private var repliesFail = false

  func failStart() { startFails = true }
  func refuseReplies() { repliesFail = true }

  func startAuthoringSession(_ project: Project, _ request: AuthoringRequest) async throws
    -> SessionID
  {
    if startFails {
      throw CrampetError(code: .agentBackendUnavailable, message: "claude isn't installed")
    }
    requests.append(request)
    return session
  }

  func reply(_ session: SessionID, _ reply: AuthoringReply) async throws {
    if repliesFail {
      throw CrampetError(code: .invalidArguments, message: "Nothing waits for that")
    }
    replies.append(reply)
  }

  func cancel(_ session: SessionID) async { cancelled.append(session) }
}
