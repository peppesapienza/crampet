import CrampetPrimitives
import Foundation
import Subprocess
import Synchronization
import System

/// A subprocess to run: executable, arguments, extra environment and working directory.
public struct ProcessCommand: Hashable, Sendable, CustomStringConvertible {
  public var executable: URL
  public var arguments: [String]
  /// Merged over the current process's environment.
  public var environment: [String: String]
  public var currentDirectory: URL?

  public init(
    _ executable: URL,
    _ arguments: [String] = [],
    environment: [String: String] = [:],
    currentDirectory: URL? = nil
  ) {
    self.executable = executable
    self.arguments = arguments
    self.environment = environment
    self.currentDirectory = currentDirectory
  }

  /// `xcrun <arguments>`, so tools follow `xcode-select` / `DEVELOPER_DIR`.
  public static func xcrun(_ arguments: [String], environment: [String: String] = [:])
    -> ProcessCommand
  {
    ProcessCommand(URL(filePath: "/usr/bin/xcrun"), arguments, environment: environment)
  }

  /// Shell-like rendering for logs and error messages (not for execution).
  public var description: String {
    ([executable.lastPathComponent] + arguments)
      .map { $0.contains(where: \.isWhitespace) || $0.isEmpty ? "'\($0)'" : $0 }
      .joined(separator: " ")
  }
}

public struct ProcessOutput: Hashable, Sendable {
  public let command: ProcessCommand
  /// The exit status, or 128 + signal number when the process was killed by a signal.
  public let exitCode: Int32
  public let stdout: Data
  public let stderr: Data

  public init(command: ProcessCommand, exitCode: Int32, stdout: Data, stderr: Data) {
    self.command = command
    self.exitCode = exitCode
    self.stdout = stdout
    self.stderr = stderr
  }

  public var succeeded: Bool { exitCode == 0 }
  public var stdoutText: String { String(decoding: stdout, as: UTF8.self) }
  public var stderrText: String { String(decoding: stderr, as: UTF8.self) }

  /// `PROCESS_FAILED` with the command, status and the tail of its output.
  public var failure: CrampetError {
    let detail = (stderr.isEmpty ? stdout : stderr).tailText()
    return CrampetError(
      code: .processFailed,
      message: "`\(command)` exited with status \(exitCode)" + (detail.isEmpty ? "" : ": \(detail)")
    )
  }
}

extension Data {
  /// The last `maxLength` bytes as trimmed UTF-8 text, for error messages.
  func tailText(maxLength: Int = 2000) -> String {
    String(decoding: suffix(maxLength), as: UTF8.self)
      .trimmingCharacters(in: .whitespacesAndNewlines)
  }
}

/// A child process started with `ProcessRunning.start`.
public protocol RunningProcess: Sendable {
  var processIdentifier: Int32 { get }
  var isRunning: Bool { get }
  /// Sends SIGINT (like Ctrl-C; `xcodebuild` and `simctl io recordVideo` stop gracefully).
  func interrupt()
  /// Sends SIGTERM.
  func terminate()
  /// Sends SIGKILL.
  func kill()
  /// Returns the exit code (128 + signal when killed by a signal) once the process has exited.
  /// Not cancellable: stop the process to end the wait.
  func waitForExit() async -> Int32
  /// Like `waitForExit()`, but returns `nil` after `timeout`. Ignores task cancellation, so
  /// cleanup code can still give a process its grace period.
  func waitForExit(timeout: Duration) async -> Int32?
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
  /// discarded when `nil`). Returns once the child has been spawned.
  func start(_ command: ProcessCommand, output: URL?) async throws -> any RunningProcess
}

extension ProcessRunning {
  /// Runs `command` and throws `PROCESS_FAILED` on a non-zero exit.
  public func run(_ command: ProcessCommand, timeout: Duration? = nil) async throws
    -> ProcessOutput
  {
    try await run(command, timeout: timeout, check: true)
  }
}

/// `ProcessRunning` on swift-subprocess.
///
/// A timeout or task cancellation tears the child down with SIGTERM, then SIGKILL after
/// `killGracePeriod`. Captured output is bounded by `outputLimit`.
public struct ProcessRunner: ProcessRunning {
  /// How long a child gets to exit after SIGTERM (on timeout or cancellation) before SIGKILL.
  public let killGracePeriod: Duration
  /// The most stdout (and, separately, stderr) bytes `run` captures before failing.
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

  public func start(_ command: ProcessCommand, output: URL?) async throws -> any RunningProcess {
    try await SubprocessChild.start(command, configuration(for: command), log: output)
  }

  private func configuration(for command: ProcessCommand) -> Configuration {
    var options = PlatformOptions()
    options.teardownSequence = [.gracefulShutDown(allowedDurationToNextStep: killGracePeriod)]
    let overrides = Dictionary(
      uniqueKeysWithValues: command.environment.map {
        (Environment.Key(stringLiteral: $0.key), Optional($0.value))
      })
    return Configuration(
      executable: .path(FilePath(command.executable.path)),
      arguments: Arguments(command.arguments),
      environment: overrides.isEmpty ? .inherit : .inherit.updating(overrides),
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

/// A long-running child.
///
/// swift-subprocess only hands out an `Execution` inside `run`'s body, so the body stays open for
/// the child's lifetime: it copies the output to the log and applies the signals sent through
/// `signals`. The output stream ends when the child exits, which ends the body and the run.
final class SubprocessChild: RunningProcess {
  let processIdentifier: Int32
  private let signals: AsyncStream<Signal>.Continuation
  private let exit: ExitSignal

  private init(
    processIdentifier: Int32, signals: AsyncStream<Signal>.Continuation, exit: ExitSignal
  ) {
    self.processIdentifier = processIdentifier
    self.signals = signals
    self.exit = exit
  }

  static func start(_ command: ProcessCommand, _ configuration: Configuration, log: URL?)
    async throws -> SubprocessChild
  {
    let output = try log.map(FileHandle.init(truncatingForWritingTo:))
    let (pending, signals) = AsyncStream.makeStream(of: Signal.self)
    let (spawned, spawn) = AsyncThrowingStream.makeStream(of: Int32.self)
    let exit = ExitSignal()

    Task {
      defer { try? output?.close() }
      do {
        let result = try await ProcessRunner.launching(command) {
          try await Subprocess.run(
            configuration, input: .none, output: .sequence, error: .combinedWithOutput
          ) {
            execution in
            spawn.yield(execution.processIdentifier.value)
            spawn.finish()
            await withTaskGroup(of: Void.self) { group in
              group.addTask {
                for await signal in pending { try? execution.send(signal: signal) }
              }
              do {
                for try await buffer in execution.standardOutput {
                  buffer.withUnsafeBytes { bytes in try? output?.write(contentsOf: Data(bytes)) }
                }
              } catch {}
              group.cancelAll()
            }
          }
        }
        exit.finish(result.terminationStatus.exitCode)
      } catch {
        spawn.finish(throwing: error)
        exit.finish(-1)  // never spawned, or lost track of it
      }
    }

    for try await pid in spawned {
      return SubprocessChild(processIdentifier: pid, signals: signals, exit: exit)
    }
    throw CrampetError(code: .processFailed, message: "`\(command)` didn't start")
  }

  var isRunning: Bool { exit.code == nil }

  func interrupt() { send(.interrupt) }
  func terminate() { send(.terminate) }
  func kill() { send(.kill) }

  func waitForExit() async -> Int32 {
    await exit.wait()
  }

  func waitForExit(timeout: Duration) async -> Int32? {
    await exit.wait(timeout: timeout, cancellable: false)
  }

  private func send(_ signal: Signal) {
    if isRunning { signals.yield(signal) }
  }
}

extension FileHandle {
  /// Creates (or truncates) the file at `url` and opens it for writing.
  fileprivate convenience init(truncatingForWritingTo url: URL) throws {
    guard FileManager.default.createFile(atPath: url.path, contents: nil) else {
      throw CrampetError(code: .processFailed, message: "Can't create output file \(url.path)")
    }
    try self.init(forWritingTo: url)
  }
}

extension TerminationStatus {
  /// The exit status, or 128 + signal number when the process was killed by a signal.
  var exitCode: Int32 {
    switch self {
    case .exited(let code): Int32(code)
    case .signaled(let signal): 128 + Int32(signal)
    }
  }
}

/// A one-shot "process exited with code" event that any number of tasks can await.
///
/// Uses a `Mutex` because waiters can register and time out from any task, and the code is read
/// synchronously (`isRunning`); the lock only guards the code and the waiter table.
final class ExitSignal: Sendable {
  private struct Waiter {
    let continuation: CheckedContinuation<Int32?, Never>
    var timer: Task<Void, Never>?
  }

  private struct State {
    var code: Int32?
    var waiters: [UUID: Waiter] = [:]
  }

  private let state = Mutex(State())

  var code: Int32? { state.withLock { $0.code } }

  /// Records the exit code and resumes every waiter. Later calls are ignored.
  func finish(_ code: Int32) {
    let waiters = state.withLock { state in
      guard state.code == nil else { return [Waiter]() }
      state.code = code
      defer { state.waiters = [:] }
      return Array(state.waiters.values)
    }
    for waiter in waiters {
      waiter.timer?.cancel()
      waiter.continuation.resume(returning: code)
    }
  }

  /// Waits until `finish`; not cancellable.
  func wait() async -> Int32 {
    // Never nil: with neither a timeout nor cancellation only `finish` resumes the waiter.
    await register(id: UUID(), timeout: nil)!
  }

  /// Waits until `finish`, the timeout (if any) or, when `cancellable`, task cancellation;
  /// `nil` for the latter two.
  func wait(timeout: Duration?, cancellable: Bool) async -> Int32? {
    guard cancellable else { return await register(id: UUID(), timeout: timeout) }
    let id = UUID()
    return await withTaskCancellationHandler {
      await register(id: id, timeout: timeout, cancellable: true)
    } onCancel: {
      resume(id, with: nil)
    }
  }

  private func register(id: UUID, timeout: Duration?, cancellable: Bool = false) async -> Int32? {
    await withCheckedContinuation { continuation in
      let immediate: Int32?? = state.withLock { state in
        if let code = state.code { return .some(code) }
        if cancellable, Task.isCancelled { return .some(nil) }
        state.waiters[id] = Waiter(continuation: continuation)
        return .none
      }
      if let immediate {
        continuation.resume(returning: immediate)
        return
      }
      guard let timeout else { return }
      let timer = Task { [weak self] in
        guard (try? await Task.sleep(for: timeout)) != nil else { return }
        self?.resume(id, with: nil)
      }
      state.withLock { state in
        if state.waiters[id] != nil {
          state.waiters[id]?.timer = timer
        } else {
          timer.cancel()
        }
      }
    }
  }

  private func resume(_ id: UUID, with code: Int32?) {
    let waiter = state.withLock { $0.waiters.removeValue(forKey: id) }
    waiter?.timer?.cancel()
    waiter?.continuation.resume(returning: code)
  }
}
