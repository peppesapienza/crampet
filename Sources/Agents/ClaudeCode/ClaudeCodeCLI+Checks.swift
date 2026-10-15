import CrampetPrimitives
import CrampetProcesses
import Foundation

// What `doctor` asks Claude Code: its version, and whether it can answer with the configured
// authentication.

extension ClaudeCodeCLI {
  /// Asks `claude --version`: `2.1.289` for `2.1.289 (Claude Code)`.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `claude` can't run or answers something else;
  ///   `CancellationError` when cancelled.
  public func version() async throws -> String {
    let output: ProcessOutput
    do {
      output = try await runner.run(command(["--version"]), timeout: .seconds(30), check: true)
    } catch {
      throw try unavailable(
        error, "Can't run `claude --version`", hint: "Install Claude Code, or check it runs")
    }
    guard let version = output.stdoutText.split(whereSeparator: \.isWhitespace).first,
      version.first?.isNumber == true
    else {
      throw CrampetError(
        code: .agentBackendUnavailable,
        message: "`claude --version` answered something else: \(output.stdoutText.prefix(200))",
        hint: "Update Claude Code")
    }
    return String(version)
  }

  /// Checks that `claude` answers with the configuration's authentication, by sending it a
  /// real, minimal request (a one-word answer from Haiku, no tools). For a Claude login it asks
  /// `claude auth status` first, which costs nothing, but a login it reports can still have
  /// expired (S5, finding 4), hence the request.
  ///
  /// - Parameter timeout: How long the request may take before it's interrupted.
  /// - Returns: For `.claudeLogin`, what `claude auth status` reported; `nil` otherwise.
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` with what to do (sign in, check the key) when there's
  ///   no login or the request fails; `TIMEOUT` after `timeout`; `CancellationError` when
  ///   cancelled.
  public func checkAuthentication(timeout: Duration = .seconds(90)) async throws -> LoginStatus? {
    let login = configuration.authentication == .claudeLogin ? try await loginStatus() : nil
    if let login, !login.isLoggedIn {
      throw CrampetError(
        code: .agentBackendUnavailable, message: "Crampet's Claude Code has no login",
        hint: "Set ANTHROPIC_API_KEY, or sign in once with `\(configuration.loginCommand)`")
    }
    let directory = FileManager.default.temporaryDirectory.appending(
      path: "crampet-check-\(UUID().uuidString)", directoryHint: .isDirectory)
    defer { try? FileManager.default.removeItem(at: directory) }
    let instruction = "Answer with the single word OK."
    let turn = Turn(
      prompt: instruction, model: .haiku, systemPrompt: .replacing(instruction), maxTurns: 1,
      workingDirectory: directory)
    let result = try await run(turn, timeout: timeout)
    guard result.isError else { return login }
    throw CrampetError(
      code: .agentBackendUnavailable,
      message: "Claude Code couldn't answer: \(result.text ?? result.subtype?.rawValue ?? "error")",
      hint: configuration.authentication.failureHint(loginCommand: configuration.loginCommand))
  }

  /// `run(_:)`, interrupted after `timeout`.
  private func run(_ turn: Turn, timeout: Duration) async throws -> ClaudeCodeResult {
    try await withThrowingTaskGroup(of: ClaudeCodeResult?.self) { group in
      group.addTask { try await run(turn) }
      group.addTask {
        try await Task.sleep(for: timeout)
        return nil
      }
      // Whichever ends first; cancelling the other interrupts `claude`, or ends the sleep.
      let first = try await group.next() ?? nil
      group.cancelAll()
      guard let first else {
        throw CrampetError(
          code: .timeout, message: "Claude Code didn't answer within \(timeout)",
          hint: "Check the network, then try again")
      }
      return first
    }
  }
}

extension ClaudeCodeCLI.Configuration.Authentication {
  /// What to do when a request with this authentication fails.
  fileprivate func failureHint(loginCommand: String) -> String {
    switch self {
    case .apiKey:
      "Check ANTHROPIC_API_KEY: it may be wrong or revoked, or its account out of credit"
    case .cloudProvider: "Check the Bedrock or Vertex settings and credentials"
    case .claudeLogin: "Sign in again with `\(loginCommand)`"
    }
  }
}
