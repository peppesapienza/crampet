import CrampetEngine
import CrampetPrimitives
import Foundation
import Observation

/// The Claude Code page of the Agents screen: what agents would authenticate with, and the actions
/// that change it (ADR-0017). The key and a variable's value are typed into drafts and go to the
/// Keychain or the settings through `Engine`; neither is kept here once saved.
@MainActor @Observable
public final class AgentSignInModel {
  /// How a test request ended.
  public enum TestOutcome: Sendable, Hashable {
    case passed
    case failed(CrampetError)
  }

  /// `nil` until the first `refresh()`.
  public private(set) var state: AgentSignIn?
  /// `claude auth login` for the chosen directory, to copy into a terminal.
  public private(set) var loginCommand: String?
  public var apiKeyDraft = ""
  public var variableName = ""
  public var variableValue = ""
  public var variableIsSecret = false
  public private(set) var isSigningIn = false
  public private(set) var isTesting = false
  public private(set) var testOutcome: TestOutcome?
  /// Shown to the user, who dismisses it by setting it to `nil`.
  public var failure: CrampetError?

  private let access: any AgentAccess
  private var signIn: Task<Void, Never>?

  public init(access: some AgentAccess) {
    self.access = access
  }

  public var isolatedConfigDirectory: URL { access.isolatedClaudeConfigDirectory }

  public var canSaveAPIKey: Bool {
    !apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
  }

  /// Whether the typed name is a credential, which Engine keeps in the Keychain whatever is ticked.
  public var variableMustBeSecret: Bool {
    AgentSignIn.Variable.isAlwaysSecret(variableName.trimmingCharacters(in: .whitespaces))
  }

  public var canAddVariable: Bool {
    !variableName.trimmingCharacters(in: .whitespaces).isEmpty && !variableValue.isEmpty
  }

  /// Whether there's something for a test request to authenticate with.
  public var canTest: Bool {
    state.map { $0.credential != .missing } ?? false
  }

  /// Reads where things stand. A change that can't affect `claude` or its login (the key, say)
  /// passes `reusingClaude`, so no process runs for it.
  public func refresh(reusingClaude: Bool = false, refreshingShell: Bool = false) async {
    async let command = try? access.claudeLoginCommand()
    state = await access.agentSignIn(
      reusing: reusingClaude ? state : nil, refreshingShell: refreshingShell)
    loginCommand = await command
  }

  /// Reads everything again, the login shell's variables included: after editing `~/.zshrc` or
  /// signing in from a terminal.
  public func checkAgain() async {
    testOutcome = nil
    await refresh(refreshingShell: true)
  }

  /// Forgets what was typed, as the screen closes.
  public func discardDraft() {
    apiKeyDraft = ""
    variableValue = ""
  }

  public func saveAPIKey() async {
    await perform(reusingClaude: true) {
      try await access.saveAPIKey(apiKeyDraft)
      apiKeyDraft = ""
    }
  }

  public func removeAPIKey() async {
    await perform(reusingClaude: true) { try await access.removeAPIKey() }
  }

  public func setClaudePath(_ path: URL?) async {
    await perform(reusingClaude: true) { try await access.setClaudePath(path) }
  }

  /// `nil` is the user's own `~/.claude`.
  public func setConfigDirectory(_ directory: URL?) async {
    await perform { try await access.setClaudeConfigDirectory(directory) }
  }

  /// Starts the add form with `name`: a preset's, or one to override from the login shell.
  public func prepareVariable(name: String, value: String = "", isSecret: Bool = false) {
    variableName = name
    variableValue = value
    variableIsSecret = isSecret
  }

  public func addVariable() async {
    await perform(reusingClaude: true) {
      try await access.setAgentVariable(
        name: variableName, value: variableValue,
        isSecret: variableIsSecret || variableMustBeSecret)
      prepareVariable(name: "")
    }
  }

  public func removeVariable(named name: String) async {
    await perform(reusingClaude: true) { try await access.removeAgentVariable(named: name) }
  }

  public func signOutOfClaude() async {
    await perform { try await access.signOutOfClaude() }
  }

  /// Opens Claude Code's browser sign-in and waits for it; `cancelSignIn()` stops waiting.
  public func signInWithClaude() async {
    guard !isSigningIn else { return }
    isSigningIn = true
    defer { isSigningIn = false }
    // A task of its own so `cancelSignIn()` can stop it: the caller is a button's action. Only the
    // sign-in is in it: reading the state again in a cancelled task would fail to run `claude`.
    let task = Task { await attempt { try await access.signInWithClaude() } }
    signIn = task
    await task.value
    signIn = nil
    testOutcome = nil
    await refresh()
  }

  public func cancelSignIn() {
    signIn?.cancel()
  }

  /// Sends one real request with what agents would use.
  public func test() async {
    guard !isTesting else { return }
    isTesting = true
    testOutcome = nil
    defer { isTesting = false }
    do {
      try await access.testAgentSignIn()
      testOutcome = .passed
    } catch is CancellationError {
    } catch {
      testOutcome = .failed(CrampetError(wrapping: error))
    }
  }

  /// Runs a change to the settings, then reads them again; what was tested no longer applies.
  private func perform(reusingClaude: Bool = false, _ change: () async throws -> Void) async {
    await attempt(change)
    testOutcome = nil
    await refresh(reusingClaude: reusingClaude)
  }

  private func attempt(_ change: () async throws -> Void) async {
    do {
      try await change()
    } catch is CancellationError {
    } catch {
      failure = CrampetError(wrapping: error)
    }
  }
}

// The drafts are secrets (AGENTS.md): printing or dumping the model shows neither them nor the
// state.
extension AgentSignInModel: CustomStringConvertible, CustomDebugStringConvertible,
  CustomReflectable
{
  public nonisolated var description: String { "AgentSignInModel" }
  public nonisolated var debugDescription: String { description }
  public nonisolated var customMirror: Mirror { Mirror(self, children: [:]) }
}
