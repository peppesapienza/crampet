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
    try createConfigDirectory()
    let output: ProcessOutput
    do {
      output = try await runner.run(
        command(["auth", "login"]), timeout: timeout, check: false)
    } catch let error as CrampetError where error.code == .timeout {
      throw CrampetError(
        code: .timeout, message: "The sign-in wasn't finished in the browser within \(timeout)",
        hint: "Try again, or sign in with `\(configuration.loginCommand)` in a terminal")
    } catch {
      throw try unavailable(
        error, "Can't run `claude auth login`", hint: "Install Claude Code, or check it runs")
    }
    guard output.succeeded else {
      throw CrampetError(
        code: .agentBackendUnavailable,
        message:
          "`claude auth login` failed: \((output.stderr.isEmpty ? output.stdout : output.stderr).tailText())",
        hint: "Try again, or sign in with `\(configuration.loginCommand)` in a terminal")
    }
    return try await loginStatus()
  }

  /// Runs `claude auth logout` for Crampet's config directory.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `claude` can't run or the sign-out fails.
  public func signOut() async throws {
    try createConfigDirectory()
    let output: ProcessOutput
    do {
      output = try await runner.run(
        command(["auth", "logout"]), timeout: .seconds(30), check: false)
    } catch {
      throw try unavailable(
        error, "Can't run `claude auth logout`", hint: "Install Claude Code, or check it runs")
    }
    guard output.succeeded else {
      throw CrampetError(
        code: .agentBackendUnavailable,
        message:
          "`claude auth logout` failed: \((output.stderr.isEmpty ? output.stdout : output.stderr).tailText())"
      )
    }
  }
}

extension Data {
  /// The last `maxLength` bytes as trimmed UTF-8 text, for error messages.
  fileprivate func tailText(maxLength: Int = 1000) -> String {
    String(decoding: suffix(maxLength), as: UTF8.self)
      .trimmingCharacters(in: .whitespacesAndNewlines)
  }
}
