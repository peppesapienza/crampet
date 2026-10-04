import CrampetPrimitives
import CrampetProcesses
import Foundation

/// Runs agent turns on the Claude Code CLI: one `claude --bare -p` child process per turn
/// (ADR-0007), reading its stream-json output as it arrives.
public struct ClaudeCodeBackend<Runner: ProcessRunning>: Sendable {
  public let configuration: ClaudeCodeConfiguration
  let runner: Runner
  /// The environment `claude` may inherit from (filtered by `configuration`).
  let environment: [String: String]

  public init(
    configuration: ClaudeCodeConfiguration, runner: Runner,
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
    _ turn: ClaudeCodeTurn,
    onEvent: @escaping @Sendable (ClaudeCodeEvent) async -> Void = { _ in }
  ) async throws -> ClaudeCodeResult {
    let command = try ProcessCommand(
      claudeCode: configuration, turn: turn, environment: environment)
    try prepare(turn)
    let errorLog = turn.workingDirectory.appending(path: ".crampet-claude-stderr.log")

    let child: any StreamingProcess
    do {
      child = try await runner.startStreaming(command, errorOutput: errorLog)
    } catch let error as CrampetError {
      throw CrampetError(
        code: .agentBackendUnavailable, message: error.message,
        hint: "Install Claude Code, or set its path in Crampet's settings")
    }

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
    let result = try await withTaskCancellationHandler {
      try await reading.value
    } onCancel: {
      child.interrupt()
      Task {
        guard await child.waitForExit(timeout: grace) == nil else { return }
        child.terminate()
        guard await child.waitForExit(timeout: .seconds(5)) == nil else { return }
        child.kill()
      }
    }
    let status = await child.waitForExit()

    if let result { return result }
    try Task.checkCancellation()
    let stderr = (try? String(contentsOf: errorLog, encoding: .utf8)) ?? ""
    throw CrampetError(
      code: .agentBackendUnavailable,
      message: "`claude` exited with status \(status) without a result"
        + (stderr.isEmpty ? "" : ": \(stderr.suffix(1000))"))
  }

  /// Creates the config and working directories and writes the MCP config (owner-only, since it
  /// holds the tool session's token).
  private func prepare(_ turn: ClaudeCodeTurn) throws {
    let files = FileManager.default
    if let configDirectory = configuration.configDirectory {
      try files.createDirectory(at: configDirectory, withIntermediateDirectories: true)
    }
    try files.createDirectory(at: turn.workingDirectory, withIntermediateDirectories: true)
    guard let mcpConfig = try turn.mcpConfig() else { return }
    try? files.removeItem(at: turn.mcpConfigFile)
    guard
      files.createFile(
        atPath: turn.mcpConfigFile.path, contents: mcpConfig,
        attributes: [.posixPermissions: 0o600])
    else {
      throw CrampetError(
        code: .internal, message: "Can't write the MCP config to \(turn.mcpConfigFile.path)")
    }
  }
}

extension ClaudeCodeBackend where Runner == ProcessRunner {
  public init(configuration: ClaudeCodeConfiguration) {
    self.init(configuration: configuration, runner: ProcessRunner())
  }
}
