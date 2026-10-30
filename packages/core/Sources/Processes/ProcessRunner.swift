import CrampetPrimitives
import Foundation
import Subprocess
import System

/// `ProcessRunning` on swift-subprocess.
///
/// A timeout or task cancellation tears the child down with SIGTERM, then SIGKILL after
/// `killGracePeriod`. Captured output is bounded by `outputLimit`.
public struct ProcessRunner: ProcessRunning {
  /// How long a child gets to exit after SIGTERM (on timeout or cancellation) before SIGKILL.
  public let killGracePeriod: Duration
  /// The most stdout (and, separately, stderr) bytes `run` captures before failing, and the
  /// longest line `startStreaming` reads.
  public let outputLimit: Int

  public init(killGracePeriod: Duration = .seconds(5), outputLimit: Int = 64 << 20) {
    self.killGracePeriod = killGracePeriod
    self.outputLimit = outputLimit
  }

  public func run(_ command: ProcessCommand, timeout: Duration?, check: Bool) async throws
    -> ProcessOutput
  {
    try Task.checkCancellation()
    let configuration = configuration(for: command)
    let limit = outputLimit
    // `nil` when the timeout fires first; leaving the group cancels the run, which tears the child
    // down before the group returns.
    let finished = try await withThrowingTaskGroup(of: ProcessOutput?.self) { group in
      group.addTask {
        let result = try await Self.launching(command) {
          try await Subprocess.run(
            configuration, output: .data(limit: limit), error: .data(limit: limit))
        }
        return ProcessOutput(
          command: command, exitCode: result.terminationStatus.exitCode,
          stdout: result.standardOutput, stderr: result.standardError)
      }
      if let timeout {
        group.addTask {
          try await Task.sleep(for: timeout)
          return nil
        }
      }
      defer { group.cancelAll() }
      return try await group.next() ?? nil
    }
    // A cancelled run still returns: swift-subprocess tears the child down and reports its status.
    try Task.checkCancellation()
    guard let output = finished else {
      throw CrampetError(
        code: .timeout, message: "`\(command)` timed out after \(timeout ?? .zero)")
    }
    if check, !output.succeeded { throw output.failure }
    return output
  }

  public func start(_ command: ProcessCommand, output: URL?, redacting redaction: SecretRedaction)
    async throws -> any RunningProcess
  {
    try await SubprocessChild.start(
      command, configuration(for: command), log: output, redaction: redaction)
  }

  public func startStreaming(_ command: ProcessCommand, errorOutput: URL?) async throws
    -> any StreamingProcess
  {
    try await SubprocessChild.startStreaming(
      command, configuration(for: command), errorLog: errorOutput, maxLineLength: outputLimit)
  }

  private func configuration(for command: ProcessCommand) -> Configuration {
    var options = PlatformOptions()
    // A group of its own: a terminal's Ctrl-C reaches only crampet, which stops its children in
    // order (a driver gets its shutdown request) rather than all of them dying at once.
    // A new session is a new group too.
    if command.detachesFromTerminal {
      options.createSession = true
    } else {
      options.processGroupID = 0
    }
    options.teardownSequence = [.gracefulShutDown(allowedDurationToNextStep: killGracePeriod)]
    let variables = Dictionary(
      uniqueKeysWithValues: command.environment.map {
        (Environment.Key(stringLiteral: $0.key), $0.value)
      })
    let environment: Environment =
      if !command.inheritsEnvironment {
        .custom(variables)
      } else if variables.isEmpty {
        .inherit
      } else {
        .inherit.updating(variables.mapValues(Optional.some))
      }
    return Configuration(
      executable: .path(FilePath(command.executable.path)),
      arguments: Arguments(command.arguments),
      environment: environment,
      workingDirectory: command.currentDirectory.map { FilePath($0.path) },
      platformOptions: options
    )
  }

  /// Runs `body`, turning swift-subprocess errors (missing executable, output over the limit)
  /// into `PROCESS_FAILED`.
  static func launching<T>(_ command: ProcessCommand, _ body: () async throws -> T) async throws
    -> T
  {
    do {
      return try await body()
    } catch let error as SubprocessError {
      throw CrampetError(code: .processFailed, message: "`\(command)` failed: \(error)")
    }
  }
}
