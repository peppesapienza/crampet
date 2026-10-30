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
    #expect(model.state?.credential == .missing)

    await model.signInWithClaude()

    #expect(model.state?.credential == .claudeLogin)
    #expect(!model.isSigningIn)
    #expect(model.failure == nil)
  }

  @Test func changingTheKeyOrPathLeavesClaudeAlone() async {
    let access = FakeAgentAccess(.signedInWithClaude)
    let model = AgentSignInModel(access: access)
    await model.refresh()
    model.apiKeyDraft = "sk-ant-test"

    await model.saveAPIKey()
    await model.removeAPIKey()
    await model.setClaudePath(nil)
    await model.signOutOfClaude()
    await model.signInWithClaude()

    #expect(access.reused == [false, true, true, true, false, false])
  }

  @Test func theDraftsAreForgottenAndNeverPrinted() {
    let model = AgentSignInModel(access: FakeAgentAccess(.signedOut))
    model.apiKeyDraft = "sk-ant-secret"
    model.prepareVariable(name: "GATEWAY_TOKEN", value: "tok-secret", isSecret: true)

    var dumped = ""
    dump(model, to: &dumped)
    #expect(!dumped.contains("sk-ant-secret") && !dumped.contains("tok-secret"))
    #expect(!"\(model)".contains("sk-ant-secret") && !String(reflecting: model).contains("sk-ant"))

    model.discardDraft()
    #expect(model.apiKeyDraft.isEmpty && model.variableValue.isEmpty)
  }

  @Test func addingAVariableClearsTheFormAndReadsTheSettingsAgain() async {
    let access = FakeAgentAccess(.signedInWithClaude)
    let model = AgentSignInModel(access: access)
    #expect(!model.canAddVariable)
    model.prepareVariable(name: "CLAUDE_CODE_USE_BEDROCK", value: "1")
    #expect(model.canAddVariable)

    await model.addVariable()

    #expect(access.variables == ["CLAUDE_CODE_USE_BEDROCK": "1"])
    #expect(model.variableName.isEmpty && model.variableValue.isEmpty && !model.variableIsSecret)
    #expect(model.state?.variables.map(\.name) == ["CLAUDE_CODE_USE_BEDROCK"])

    await model.removeVariable(named: "CLAUDE_CODE_USE_BEDROCK")
    #expect(access.variables.isEmpty)
  }

  @Test func choosingADirectoryReadsItsLoginAndCommand() async {
    let access = FakeAgentAccess(.signedInWithClaude)
    let model = AgentSignInModel(access: access)
    await model.refresh()
    #expect(model.loginCommand == "claude auth login")

    await model.setConfigDirectory(model.isolatedConfigDirectory)

    #expect(model.state?.configDirectory == model.isolatedConfigDirectory)
    #expect(model.loginCommand == "CLAUDE_CONFIG_DIR=/tmp/agents claude auth login")
    #expect(access.reused.last == false, "another directory has another login")
  }

  @Test func checkingAgainReadsTheLoginShellAgain() async {
    let access = FakeAgentAccess(.signedInWithClaude)
    let model = AgentSignInModel(access: access)
    await model.refresh()
    await model.checkAgain()
    #expect(access.refreshedShell == [false, true])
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
    #expect(access.reused == [false], "read again, outside the cancelled sign-in")
    #expect(model.state?.login == .signedOut)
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
    var reused: [Bool] = []
    var refreshedShell: [Bool] = []
    var directory: URL?
    var variables: [String: String] = [:]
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

  /// What each `agentSignIn(reusing:refreshingShell:)` was given: whether an earlier answer.
  var reused: [Bool] { state.withLock(\.reused) }
  /// And whether to read the login shell again.
  var refreshedShell: [Bool] { state.withLock(\.refreshedShell) }
  var variables: [String: String] { state.withLock(\.variables) }

  nonisolated var isolatedClaudeConfigDirectory: URL { URL(filePath: "/tmp/agents") }

  func agentSignIn(reusing previous: AgentSignIn?, refreshingShell: Bool) async -> AgentSignIn {
    state.withLock { state in
      state.reused.append(previous != nil)
      state.refreshedShell.append(refreshingShell)
      return AgentSignIn(
        claudePath: nil,
        claude: .success(
          .init(executable: URL(filePath: "/usr/local/bin/claude"), version: "2.1.289")),
        configDirectory: state.directory,
        hasStoredKey: state.key != nil, apiKey: state.key == nil ? nil : .keychain,
        login: state.login == .signedOut
          ? .signedOut : .signedIn(method: "claude.ai", account: .init(email: nil, plan: nil)),
        variables: state.variables.sorted { $0.key < $1.key }.map {
          .init(name: $0.key, value: $0.value, isSecret: false, source: .crampet)
        })
    }
  }

  func setClaudeConfigDirectory(_ directory: URL?) async throws {
    state.withLock { $0.directory = directory }
  }

  func setAgentVariable(name: String, value: String, isSecret: Bool) async throws {
    state.withLock { $0.variables[name] = value }
  }

  func removeAgentVariable(named name: String) async throws {
    _ = state.withLock { $0.variables.removeValue(forKey: name) }
  }

  func claudeLoginCommand() async throws -> String {
    state.withLock { state in
      (state.directory.map { "CLAUDE_CONFIG_DIR=\($0.path) " } ?? "") + "claude auth login"
    }
  }

  func saveAPIKey(_ key: String) async throws {
    try state.withLock { state in
      if let failure = state.saveFailure { throw failure }
      state.saved.append(key)
      state.key = key
    }
  }

  func removeAPIKey() async throws { state.withLock { $0.key = nil } }
  func setClaudePath(_ path: URL?) async throws {}

  func signInWithClaude() async throws {
    if let failure = signInFailure { throw failure }
    if signInWaits { try await Task.sleep(for: .seconds(60)) }
    state.withLock { $0.login = .signedInWithClaude }
  }

  func signOutOfClaude() async throws {
    state.withLock { $0.login = .signedOut }
  }

  func testAgentSignIn() async throws {
    if let failure = testFailure { throw failure }
  }
}
