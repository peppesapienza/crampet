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
    state.map { $0.credential != .none } ?? false
  }

  public func refresh() async {
    state = await access.agentSignIn()
  }

  public func saveAPIKey() async {
    await perform {
      try access.saveAPIKey(apiKeyDraft)
      apiKeyDraft = ""
    }
  }

  public func removeAPIKey() async {
    await perform { try access.removeAPIKey() }
  }

  public func setClaudePath(_ path: URL?) async {
    await perform { try access.setClaudePath(path) }
  }

  /// Opens Claude Code's browser sign-in and waits for it; `cancelSignIn()` stops waiting.
  public func signInWithClaude() async {
    guard !isSigningIn else { return }
    isSigningIn = true
    defer { isSigningIn = false }
    // A task of its own so `cancelSignIn()` can stop it: the caller is a button's action.
    let task = Task { [access] in
      do {
        state = try await access.signInWithClaude()
        testOutcome = nil
      } catch is CancellationError {
      } catch {
        failure = CrampetError(wrapping: error)
        await refresh()
      }
    }
    signIn = task
    await task.value
    signIn = nil
  }

  public func cancelSignIn() {
    signIn?.cancel()
  }

  public func signOutOfClaude() async {
    do {
      state = try await access.signOutOfClaude()
      testOutcome = nil
    } catch {
      failure = CrampetError(wrapping: error)
    }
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
  private func perform(_ change: () throws -> Void) async {
    do {
      try change()
    } catch {
      failure = CrampetError(wrapping: error)
    }
    testOutcome = nil
    await refresh()
  }
}
