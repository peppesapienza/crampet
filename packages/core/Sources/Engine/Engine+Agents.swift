import CrampetAgents
import CrampetPrimitives
import Foundation

// How agents authenticate, for the app's Settings and `doctor` (ADR-0012). The key and the
// `claude` path are stored here; the Claude login is Claude Code's, which this only starts and
// reads the status of. Neither the key nor the token appears in any value Engine returns.

extension Engine {
  /// Where the `claude` CLI is and how it would authenticate, as `doctor` and a run would find it.
  /// Reads the settings and the Keychain and runs `claude --version` and `claude auth status` (two
  /// child processes, together), so it costs no model request.
  ///
  /// - Parameter previous: An earlier answer. When `claude` is still the same program, its version
  ///   and login are taken from it and no process runs: right after the key changed, say.
  @concurrent
  public nonisolated func agentSignIn(reusing previous: AgentSignIn? = nil) async -> AgentSignIn {
    await claudeSetup.state(reusing: previous)
  }

  /// Keeps `key` in the Keychain for agents to authenticate with, unless `ANTHROPIC_API_KEY` is
  /// set, which comes first.
  ///
  /// - Throws: `INVALID_ARGS` for an empty key; `STORAGE_FAILED` when the Keychain refuses.
  @concurrent
  public nonisolated func saveAPIKey(_ key: String) async throws {
    let key = key.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !key.isEmpty else {
      throw CrampetError(
        code: .invalidArguments, message: "The API key is empty",
        hint: "Paste a key from console.anthropic.com")
    }
    try adapters.apiKeys.save(key)
  }

  /// Forgets the key in the Keychain; agents then use the Claude login.
  ///
  /// - Throws: `STORAGE_FAILED` when the Keychain refuses.
  @concurrent
  public nonisolated func removeAPIKey() async throws {
    try adapters.apiKeys.remove()
  }

  /// Makes agents run `path` instead of the `claude` found on `PATH`; `nil` goes back to finding it.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `path` isn't a program; `STORAGE_FAILED` when the
  ///   settings can't be written.
  @concurrent
  public nonisolated func setClaudePath(_ path: URL?) async throws {
    if let path { _ = try ClaudeCodeCLI.Configuration(environment: environment, executable: path) }
    try MachineSettings.update(at: configuration.settings) { $0.claudePath = path?.path }
  }

  /// Signs in to Claude Code with the user's Claude account, in Crampet's config directory: Claude
  /// Code opens the browser and this returns once the user has finished there. Cancelling the
  /// calling task stops it.
  ///
  /// - Throws: `TIMEOUT` when it isn't finished in 10 minutes; `AGENT_BACKEND_UNAVAILABLE` when
  ///   `claude` can't run or the sign-in fails.
  @concurrent
  public nonisolated func signInWithClaude() async throws {
    _ = try await claudeSetup.loginCLI().signIn()
  }

  /// Signs out of the login in Crampet's config directory (not the user's own `claude` login).
  @concurrent
  public nonisolated func signOutOfClaude() async throws {
    try await claudeSetup.loginCLI().signOut()
  }

  /// Sends one minimal request with the authentication a run would use, because a login that
  /// `auth status` reports can still have expired (ADR-0012). Costs a fraction of a cent.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` with what to do (sign in, check the key); `TIMEOUT`.
  @concurrent
  public nonisolated func testAgentSignIn() async throws {
    _ = try await claudeSetup.cli().checkAuthentication()
  }

  nonisolated var claudeSetup: ClaudeSetup {
    ClaudeSetup(
      environment: environment, settings: configuration.settings, apiKeys: adapters.apiKeys)
  }
}
