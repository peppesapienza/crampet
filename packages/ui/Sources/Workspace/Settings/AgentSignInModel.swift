import CrampetEngine
import CrampetPrimitives
import Foundation
import Observation

/// Settings' sign-in section: what agents would authenticate with, and the actions that change it.
/// The key is typed into `apiKeyDraft` and goes to the Keychain through `Engine`; it is never kept
/// here once saved.
@MainActor @Observable
public final class AgentSignInModel {
  /// How a test request ended.
  public enum TestOutcome: Sendable, Hashable {
    case passed
    case failed(CrampetError)
  }

  /// `nil` until the first `refresh()`.
  public private(set) var state: AgentSignIn?
  public var apiKeyDraft = ""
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

  public var canSaveAPIKey: Bool {
    !apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
  }

  /// Whether there's something for a test request to authenticate with.
  public var canTest: Bool {
    state.map { $0.credential != .missing } ?? false
  }

  /// Reads where things stand. A change that can't affect `claude` or its login (the key, say)
  /// passes `reusingClaude`, so no process runs for it.
  public func refresh(reusingClaude: Bool = false) async {
    state = await access.agentSignIn(reusing: reusingClaude ? state : nil)
  }

  /// Forgets the typed key, as Settings closes.
  public func discardDraft() {
    apiKeyDraft = ""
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

// The draft is a secret (AGENTS.md): printing or dumping the model shows neither it nor the state.
extension AgentSignInModel: CustomStringConvertible, CustomDebugStringConvertible,
  CustomReflectable
{
  public nonisolated var description: String { "AgentSignInModel" }
  public nonisolated var debugDescription: String { description }
  public nonisolated var customMirror: Mirror { Mirror(self, children: [:]) }
}
