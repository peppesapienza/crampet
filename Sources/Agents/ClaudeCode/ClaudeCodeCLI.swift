import CrampetPrimitives
import CrampetProcesses
import Foundation

/// Runs agent turns on the Claude Code CLI: one `claude -p` child process per turn (ADR-0007),
/// reading its stream-json output as it arrives.
public struct ClaudeCodeCLI: Sendable {
  public let configuration: Configuration
  let runner: any ProcessRunning
  /// The environment `claude` may inherit from (filtered by `configuration`).
  let environment: [String: String]

  public init(
    configuration: Configuration, runner: some ProcessRunning = ProcessRunner(),
    environment: [String: String] = ProcessInfo.processInfo.environment
  ) {
    self.configuration = configuration
    self.runner = runner
    self.environment = environment
  }

  /// Runs `turn` until Claude Code reports its result, passing every event to `onEvent` as it
  /// arrives.
  ///
  /// Cancelling the calling task interrupts the turn with SIGINT, like Ctrl-C; if it hasn't
  /// exited after `interruptGracePeriod` it's terminated.
  ///
  /// - Returns: The turn's result, including failed turns (`isError`, e.g. a bad API key) and,
  ///   when the turn was cancelled, the result Claude Code reported on its way out, so its cost
  ///   still counts.
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `claude` can't be started or exits without a
  ///   result; `CancellationError` when cancelled before any result.
  public func run(
    _ turn: Turn,
    onEvent: @escaping @Sendable (ClaudeCodeEvent) async -> Void = { _ in }
  ) async throws -> ClaudeCodeResult {
    let child = try await start(turn)
    let result = try await readResult(of: child, onEvent: onEvent)
    let status = await child.waitForExit()
    if let result { return result }
    try Task.checkCancellation()
    throw noResult(status: status, turn: turn)
  }

  /// Asks `claude auth status` whether Crampet's config directory has a login.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `claude` can't run or answers something else;
  ///   `CancellationError` when cancelled.
  public func loginStatus() async throws -> LoginStatus {
    try createConfigDirectory()
    let output: ProcessOutput
    do {
      output = try await runner.run(
        command(["auth", "status", "--json"]), timeout: .seconds(30), check: false)
    } catch {
      throw try unavailable(
        error, "Can't run `claude auth status`", hint: "Install Claude Code, or check it runs")
    }
    do {
      return try LoginStatus(statusJSON: output.stdout)
    } catch {
      throw CrampetError(
        code: .agentBackendUnavailable,
        message: "`claude auth status` answered something else: \(output.stdoutText.suffix(500))",
        hint: "Update Claude Code")
    }
  }

  /// `claude <arguments>`, with only the environment the configuration allows.
  func command(_ arguments: [String], in directory: URL? = nil) -> ProcessCommand {
    ProcessCommand(
      configuration.executable, arguments,
      environment: configuration.environment(inheriting: environment),
      inheritsEnvironment: false, currentDirectory: directory)
  }

  /// `claude` running `turn`: with `--bare`, unless it's a subscription login (OAuth), which
  /// `--bare` never reads.
  func command(for turn: Turn) throws -> ProcessCommand {
    let bare = configuration.authentication.isBare ? ["--bare"] : []
    return command(bare + (try turn.arguments()), in: turn.workingDirectory)
  }

  // MARK: - Steps of a turn

  /// Prepares the config and working directories and starts `claude` on `turn`.
  private func start(_ turn: Turn) async throws -> any StreamingProcess {
    let claude = try command(for: turn)
    try createConfigDirectory()
    try turn.prepareWorkingDirectory()
    do {
      return try await runner.startStreaming(claude, errorOutput: turn.errorLogFile)
    } catch {
      throw try unavailable(
        error, "Can't start `claude`",
        hint: "Install Claude Code, or set its path in Crampet's settings")
    }
  }

  /// Passes each of `child`'s events to `onEvent` until it closes stdout, and returns the result
  /// it reported, if any. Cancelling the calling task stops `child` (SIGINT, escalating after
  /// `interruptGracePeriod`) but keeps reading, since Claude Code still prints the result that
  /// carries the turn's cost.
  private func readResult(
    of child: any StreamingProcess,
    onEvent: @escaping @Sendable (ClaudeCodeEvent) async -> Void
  ) async throws -> ClaudeCodeResult? {
    // A task of its own, not the caller's: iterating `lines` stops as soon as the iterating task
    // is cancelled.
    let reading = Task<ClaudeCodeResult?, any Error> {
      var result: ClaudeCodeResult?
      for try await line in child.lines {
        let event = ClaudeCodeEvent(line: line)
        if case .finished(let finished) = event { result = finished }
        await onEvent(event)
      }
      return result
    }
    let grace = configuration.interruptGracePeriod
    return try await withTaskCancellationHandler {
      try await reading.value
    } onCancel: {
      // `onCancel` can't wait, and stopping does.
      Task { await child.stopEscalating(interruptGrace: grace) }
    }
  }

  /// The error for a `claude` that exited with `status` without a result, ending with its stderr.
  private func noResult(status: Int32, turn: Turn) -> CrampetError {
    let stderr = (try? String(contentsOf: turn.errorLogFile, encoding: .utf8)) ?? ""
    return CrampetError(
      code: .agentBackendUnavailable,
      message: "`claude` exited with status \(status) without a result"
        + (stderr.isEmpty ? "" : ": \(stderr.suffix(1000))"))
  }

  // MARK: - Helpers

  /// Creates Crampet's `CLAUDE_CONFIG_DIR`, if it has one.
  private func createConfigDirectory() throws {
    guard let configDirectory = configuration.configDirectory else { return }
    try FileManager.default.ensureDirectory(at: configDirectory)
  }

  /// `AGENT_BACKEND_UNAVAILABLE` for `error`, which happened while doing `action`.
  ///
  /// - Throws: `CancellationError` instead when the task was cancelled, since that's why `error`
  ///   happened.
  private func unavailable(_ error: any Error, _ action: String, hint: String) throws
    -> CrampetError
  {
    try Task.checkCancellation()
    return CrampetError(
      code: .agentBackendUnavailable,
      message: "\(action): \((error as? CrampetError)?.message ?? "\(error)")", hint: hint)
  }
}
