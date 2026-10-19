import CrampetPrimitives
import Foundation

/// A child process started with `ProcessRunning.start` or `startStreaming`.
public protocol RunningProcess: Sendable {
  var processIdentifier: Int32 { get }
  var isRunning: Bool { get }
  /// Sends SIGINT (like Ctrl-C; `xcodebuild` and `simctl io recordVideo` stop gracefully).
  func interrupt()
  func terminate()
  func kill()
  /// Returns the exit code (128 + signal when killed by a signal) once the process has exited.
  /// Not cancellable: stop the process to end the wait.
  func waitForExit() async -> Int32
  /// Like `waitForExit()`, but returns `nil` after `timeout`. Ignores task cancellation, so
  /// cleanup code can still give a process its grace period.
  func waitForExit(timeout: Duration) async -> Int32?
}

extension RunningProcess {
  /// Stops the process like Ctrl-C, escalating if it doesn't listen: SIGINT, then SIGTERM after
  /// `interruptGrace`, then SIGKILL after `terminateGrace`. Returns once it has exited. Ignores
  /// task cancellation, like `waitForExit(timeout:)`, so cleanup still runs to the end.
  public func stopEscalating(
    interruptGrace: Duration = .seconds(10), terminateGrace: Duration = .seconds(5)
  ) async {
    interrupt()
    if await waitForExit(timeout: interruptGrace) != nil { return }
    terminate()
    if await waitForExit(timeout: terminateGrace) != nil { return }
    kill()
    _ = await waitForExit()
  }
}

/// A child process whose stdout is read line by line, started with `ProcessRunning.startStreaming`.
public protocol StreamingProcess: RunningProcess {
  /// Stdout split on LF only, without the terminator, so NDJSON records whose strings contain
  /// U+2028 or U+2029 stay whole. A final line without a terminator is delivered too.
  ///
  /// Single consumer. Finishes when the child closes stdout; throws `PROCESS_FAILED` when a line
  /// exceeds the runner's limit. Lines are buffered until read.
  var lines: AsyncThrowingStream<String, any Error> { get }
}

/// Runs subprocesses. `ProcessRunner` is the real one; tests substitute a fake that replays
/// recorded output.
public protocol ProcessRunning: Sendable {
  /// Runs `command` to completion and captures its output.
  ///
  /// - Throws: `TIMEOUT` after `timeout` and `CancellationError` when the task is cancelled (both
  ///   stop the child first); `PROCESS_FAILED` on a non-zero exit when `check` is true, or when the
  ///   executable can't be launched.
  func run(_ command: ProcessCommand, timeout: Duration?, check: Bool) async throws -> ProcessOutput

  /// Starts a long-running child that writes stdout and stderr to `output` (created or truncated;
  /// discarded when `nil`), each line with `redaction`'s secrets shown as `${secrets.NAME}`.
  /// Returns once the child has been spawned.
  func start(_ command: ProcessCommand, output: URL?, redacting redaction: SecretRedaction)
    async throws -> any RunningProcess

  /// Starts a long-running child whose stdout is read through `lines`; stderr goes to
  /// `errorOutput` (created or truncated; discarded when `nil`). Returns once the child has been
  /// spawned.
  func startStreaming(_ command: ProcessCommand, errorOutput: URL?) async throws
    -> any StreamingProcess
}

extension ProcessRunning {
  /// Starts a long-running child whose output is written to `output` as it is.
  public func start(_ command: ProcessCommand, output: URL?) async throws -> any RunningProcess {
    try await start(command, output: output, redacting: .none)
  }

  /// Runs `command` and throws `PROCESS_FAILED` on a non-zero exit.
  public func run(_ command: ProcessCommand, timeout: Duration? = nil) async throws
    -> ProcessOutput
  {
    try await run(command, timeout: timeout, check: true)
  }
}
