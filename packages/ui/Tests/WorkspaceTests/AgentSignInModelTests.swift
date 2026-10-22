import CrampetEngine
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetWorkspace

@MainActor
struct AgentSignInModelTests {
  @Test func refreshShowsWhatAgentsWouldUse() async {
    let model = AgentSignInModel(access: FakeAgentAccess(.signedInWithClaude))
    #expect(model.state == nil && !model.canTest)

    await model.refresh()

    #expect(model.state?.credential == .claudeLogin)
    #expect(model.canTest)
  }

  @Test func savingAKeyClearsTheDraftAndReadsTheSettingsAgain() async {
    let access = FakeAgentAccess(.signedInWithClaude)
    let model = AgentSignInModel(access: access)
    model.apiKeyDraft = "sk-ant-test"
    #expect(model.canSaveAPIKey)

    await model.saveAPIKey()

    #expect(access.saved == ["sk-ant-test"])
    #expect(model.apiKeyDraft.isEmpty && !model.canSaveAPIKey)
    #expect(model.state?.credential == .apiKey(.keychain))
    #expect(model.state?.hasStoredKey == true)
  }

  @Test func aKeyThatCantBeSavedIsKeptInTheDraftAndReported() async {
    let access = FakeAgentAccess(.signedInWithClaude)
    access.saveFailure = CrampetError(code: .storageFailed, message: "Keychain is locked")
    let model = AgentSignInModel(access: access)
    model.apiKeyDraft = "sk-ant-test"

    await model.saveAPIKey()

    #expect(model.failure?.message == "Keychain is locked")
    #expect(model.apiKeyDraft == "sk-ant-test")
    #expect(model.state?.hasStoredKey == false)
  }

  @Test func removingTheKeyGoesBackToTheLogin() async {
    let model = AgentSignInModel(access: FakeAgentAccess(.signedInWithClaude, key: "sk-ant-test"))
    await model.refresh()
    #expect(model.state?.credential == .apiKey(.keychain))

    await model.removeAPIKey()

    #expect(model.state?.credential == .claudeLogin)
  }

  @Test func signingInShowsTheNewLogin() async {
    let model = AgentSignInModel(access: FakeAgentAccess(.signedOut))
    await model.refresh()
    #expect(model.state?.credential == AgentSignIn.Credential.none)

    await model.signInWithClaude()

    #expect(model.state?.credential == .claudeLogin)
    #expect(!model.isSigningIn)
    #expect(model.failure == nil)
  }

  @Test func aSignInThatFailsIsReported() async {
    let access = FakeAgentAccess(.signedOut)
    access.signInFailure = CrampetError(code: .timeout, message: "Not finished")
    let model = AgentSignInModel(access: access)

    await model.signInWithClaude()

    #expect(model.failure?.code == .timeout)
    #expect(model.state != nil, "read again, so it shows where things stand")
    #expect(!model.isSigningIn)
  }

  @Test func cancellingASignInEndsItWithoutAFailure() async {
    let access = FakeAgentAccess(.signedOut)
    access.signInWaits = true
    let model = AgentSignInModel(access: access)

    let signingIn = Task { await model.signInWithClaude() }
    while !model.isSigningIn { await Task.yield() }
    model.cancelSignIn()
    await signingIn.value

    #expect(!model.isSigningIn)
    #expect(model.failure == nil)
    #expect(model.state == nil)
  }

  @Test func aTestRequestPassesOrSaysWhatToDo() async {
    let access = FakeAgentAccess(.signedInWithClaude)
    let model = AgentSignInModel(access: access)
    await model.refresh()

    await model.test()
    #expect(model.testOutcome == .passed)

    access.testFailure = CrampetError(
      code: .agentBackendUnavailable, message: "Claude Code couldn't answer",
      hint: "Sign in again")
    await model.test()
    #expect(model.testOutcome == .failed(access.testFailure!))
    #expect(!model.isTesting)

    await model.removeAPIKey()
    #expect(model.testOutcome == nil, "a changed setting voids the result")
  }
}

/// An `AgentAccess` with a login and a key in memory.
final class FakeAgentAccess: AgentAccess {
  enum Login { case signedInWithClaude, signedOut }

  private struct State {
    var login: Login
    var key: String?
    var saved: [String] = []
    var saveFailure: CrampetError?
    var signInFailure: CrampetError?
    var signInWaits = false
    var testFailure: CrampetError?
  }

  private let state: Mutex<State>

  init(_ login: Login, key: String? = nil) {
    state = Mutex(State(login: login, key: key))
  }

  var saved: [String] { state.withLock(\.saved) }
  var saveFailure: CrampetError? {
    get { state.withLock(\.saveFailure) }
    set { state.withLock { $0.saveFailure = newValue } }
  }
  var signInFailure: CrampetError? {
    get { state.withLock(\.signInFailure) }
    set { state.withLock { $0.signInFailure = newValue } }
  }
  var signInWaits: Bool {
    get { state.withLock(\.signInWaits) }
    set { state.withLock { $0.signInWaits = newValue } }
  }
  var testFailure: CrampetError? {
    get { state.withLock(\.testFailure) }
    set { state.withLock { $0.testFailure = newValue } }
  }

  func agentSignIn() async -> AgentSignIn {
    state.withLock { state in
      AgentSignIn(
        claudePath: nil,
        claude: .success(
          .init(executable: URL(filePath: "/usr/local/bin/claude"), version: "2.1.289")),
        hasStoredKey: state.key != nil, apiKey: state.key == nil ? nil : .keychain,
        login: state.login == .signedOut ? .signedOut : .signedIn(method: "claude.ai"))
    }
  }

  func saveAPIKey(_ key: String) throws {
    try state.withLock { state in
      if let failure = state.saveFailure { throw failure }
      state.saved.append(key)
      state.key = key
    }
  }

  func removeAPIKey() throws { state.withLock { $0.key = nil } }
  func setClaudePath(_ path: URL?) throws {}

  func signInWithClaude() async throws -> AgentSignIn {
    if let failure = signInFailure { throw failure }
    if signInWaits { try await Task.sleep(for: .seconds(60)) }
    state.withLock { $0.login = .signedInWithClaude }
    return await agentSignIn()
  }

  func signOutOfClaude() async throws -> AgentSignIn {
    state.withLock { $0.login = .signedOut }
    return await agentSignIn()
  }

  func testAgentSignIn() async throws {
    if let failure = testFailure { throw failure }
  }
}
