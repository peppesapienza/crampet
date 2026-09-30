import CrampetPrimitives
import Foundation
import Synchronization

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
    let detail = Self.tail(stderr.isEmpty ? stdout : stderr)
    return CrampetError(
      code: .processFailed,
      message: "`\(command)` exited with status \(exitCode)" + (detail.isEmpty ? "" : ": \(detail)")
    )
  }

  static func tail(_ data: Data, maxLength: Int = 2000) -> String {
    let text = String(decoding: data.suffix(maxLength), as: UTF8.self)
    return text.trimmingCharacters(in: .whitespacesAndNewlines)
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
  /// discarded when `nil`).
  func start(_ command: ProcessCommand, output: URL?) throws -> any RunningProcess
}

extension ProcessRunning {
  /// Runs `command` and throws `PROCESS_FAILED` on a non-zero exit.
  public func run(_ command: ProcessCommand, timeout: Duration? = nil) async throws
    -> ProcessOutput
  {
    try await run(command, timeout: timeout, check: true)
  }
}

/// `ProcessRunning` on Foundation's `Process`.
///
/// Output is captured through temporary files rather than pipes, so a chatty child can never block
/// on a full pipe buffer, and a grandchild that inherits the descriptors can't keep a read open.
public struct ProcessRunner: ProcessRunning {
  /// How long a child gets to exit after SIGTERM (on timeout or cancellation) before SIGKILL.
  public let killGracePeriod: Duration

  public init(killGracePeriod: Duration = .seconds(5)) {
    self.killGracePeriod = killGracePeriod
  }

  public func run(_ command: ProcessCommand, timeout: Duration?, check: Bool) async throws
    -> ProcessOutput
  {
    try Task.checkCancellation()
    let files = FileManager.default
    let directory = files.temporaryDirectory.appending(path: "crampet-process-\(UUID())")
    try files.createDirectory(at: directory, withIntermediateDirectories: true)
    defer { try? files.removeItem(at: directory) }
    let stdoutURL = directory.appending(path: "stdout")
    let stderrURL = directory.appending(path: "stderr")

    let child = try ChildProcess.launch(
      command, stdout: try Self.openForWriting(stdoutURL),
      stderr: try Self.openForWriting(stderrURL)
    )
    // `nil` on timeout or cancellation: stop the child, then report which one it was.
    let exited = await child.waitForExitOrCancellation(timeout: timeout)
    let finished = exited != nil
    let exitCode = if let exited { exited } else { await stop(child) }

    let output = ProcessOutput(
      command: command,
      exitCode: exitCode,
      stdout: (try? Data(contentsOf: stdoutURL)) ?? Data(),
      stderr: (try? Data(contentsOf: stderrURL)) ?? Data()
    )
    try Task.checkCancellation()
    if !finished, let timeout {
      throw CrampetError(
        code: .timeout,
        message: "`\(command)` timed out after \(timeout)",
        hint: ProcessOutput.tail(output.stderr).nilIfEmpty
      )
    }
    if check, !output.succeeded { throw output.failure }
    return output
  }

  public func start(_ command: ProcessCommand, output: URL?) throws -> any RunningProcess {
    let handle = try output.map(Self.openForWriting) ?? FileHandle.nullDevice
    return try ChildProcess.launch(command, stdout: handle, stderr: handle)
  }

  /// SIGTERM, then SIGKILL after the grace period.
  private func stop(_ child: ChildProcess) async -> Int32 {
    child.terminate()
    if let code = await child.waitForExit(timeout: killGracePeriod) { return code }
    child.kill()
    return await child.waitForExit()
  }

  private static func openForWriting(_ url: URL) throws -> FileHandle {
    guard FileManager.default.createFile(atPath: url.path, contents: nil) else {
      throw CrampetError(code: .processFailed, message: "Can't create output file \(url.path)")
    }
    return try FileHandle(forWritingTo: url)
  }
}

/// A launched `Process` plus its exit signal.
final class ChildProcess: RunningProcess {
  private let process: Process
  private let exit: ExitSignal

  private init(process: Process, exit: ExitSignal) {
    self.process = process
    self.exit = exit
  }

  /// Launches `command`; the output handles are closed in this process once the child has them.
  static func launch(_ command: ProcessCommand, stdout: FileHandle, stderr: FileHandle) throws
    -> ChildProcess
  {
    let process = Process()
    process.executableURL = command.executable
    process.arguments = command.arguments
    if !command.environment.isEmpty {
      process.environment = ProcessInfo.processInfo.environment.merging(command.environment) {
        $1
      }
    }
    if let directory = command.currentDirectory {
      process.currentDirectoryURL = directory
    }
    process.standardInput = FileHandle.nullDevice
    process.standardOutput = stdout
    process.standardError = stderr

    let exit = ExitSignal()
    // Captures only the signal, so there is no process → handler → process cycle.
    process.terminationHandler = { process in
      let status = process.terminationStatus
      exit.finish(process.terminationReason == .uncaughtSignal ? 128 + status : status)
    }
    defer {
      try? stdout.close()
      if stderr !== stdout { try? stderr.close() }
    }
    do {
      try process.run()
    } catch {
      throw CrampetError(
        code: .processFailed,
        message: "Couldn't launch `\(command)`: \(error.localizedDescription)"
      )
    }
    return ChildProcess(process: process, exit: exit)
  }

  var processIdentifier: Int32 { process.processIdentifier }
  var isRunning: Bool { exit.code == nil }

  func interrupt() {
    if isRunning { process.interrupt() }
  }

  func terminate() {
    if isRunning { process.terminate() }
  }

  func kill() {
    if isRunning { _ = Darwin.kill(process.processIdentifier, SIGKILL) }
  }

  func waitForExit() async -> Int32 {
    await exit.wait()
  }

  func waitForExit(timeout: Duration) async -> Int32? {
    await exit.wait(timeout: timeout, cancellable: false)
  }

  /// `nil` on timeout (if any) or task cancellation.
  func waitForExitOrCancellation(timeout: Duration?) async -> Int32? {
    await exit.wait(timeout: timeout, cancellable: true)
  }
}

/// A one-shot "process exited with code" event that any number of tasks can await.
///
/// Uses a `Mutex` because it is resumed from Foundation's termination handler (an arbitrary
/// thread), not from Swift concurrency; the lock only guards the code and the waiter table.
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

extension String {
  var nilIfEmpty: String? { isEmpty ? nil : self }
}
