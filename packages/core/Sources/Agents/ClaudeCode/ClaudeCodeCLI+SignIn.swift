import CrampetPrimitives
import CrampetProcesses
import Foundation

// Signing in and out of the login in Crampet's config directory (ADR-0012). Crampet starts
// Anthropic's own commands and never sees the token: Claude Code keeps it in its Keychain entry.

extension ClaudeCodeCLI {
  /// Runs `claude auth login`, which opens the browser and ends when the user has signed in there.
  /// Cancelling the calling task stops it.
  ///
  /// - Returns: The login `claude auth status` reports afterwards.
  /// - Throws: `TIMEOUT` when the browser sign-in isn't finished after `timeout`;
  ///   `AGENT_BACKEND_UNAVAILABLE` when `claude` can't run or the sign-in fails.
  public func signIn(timeout: Duration = .seconds(600)) async throws -> LoginStatus {
    do {
      try await runAuth("login", timeout: timeout, failureHint: signInHint)
    } catch let error as CrampetError where error.code == .timeout {
      throw CrampetError(
        code: .timeout, message: "The sign-in wasn't finished in the browser within \(timeout)",
        hint: signInHint)
    }
    return try await loginStatus()
  }

  /// Runs `claude auth logout` for Crampet's config directory.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `claude` can't run or the sign-out fails.
  public func signOut() async throws {
    try await runAuth("logout", timeout: .seconds(30), failureHint: nil)
  }

  private var signInHint: String {
    "Try again, or sign in with `\(configuration.loginCommand)` in a terminal"
  }

  private func runAuth(_ subcommand: String, timeout: Duration, failureHint: String?) async throws {
    try createConfigDirectory()
    let output: ProcessOutput
    do {
      output = try await runner.run(
        command(["auth", subcommand]), timeout: timeout, check: false)
    } catch let error as CrampetError where error.code == .timeout {
      throw error
    } catch {
      throw try unavailable(
        error, "Can't run `claude auth \(subcommand)`",
        hint: "Install Claude Code, or check it runs")
    }
    guard output.succeeded else {
      throw CrampetError(
        code: .agentBackendUnavailable, message: output.failure.message,
        hint: failureHint)
    }
  }
}
