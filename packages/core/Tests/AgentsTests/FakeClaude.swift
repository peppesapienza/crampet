import CrampetPrimitives
import Foundation
import Synchronization

@testable import CrampetProcesses

/// A `claude` that prints `lines`, then exits, or waits for a signal first. `run` answers
/// `--version` with `version` and anything else (`auth status`) with `status`.
final class FakeClaude: ProcessRunning {
  private struct State {
    var command: ProcessCommand?
    var commands: [ProcessCommand] = []
    var signals: [Int32] = []
  }

  private let lines: [String]
  private let exitCode: Int32
  private let failsToStart: Bool
  private let untilInterrupted: Bool
  private let afterInterrupt: [String]
  private let ignoresInterrupt: Bool
  private let status: String?
  private let version: String?
  private let signInExitCode: Int32
  private let state = Mutex(State())

  init(
    lines: [String], exitCode: Int32 = 0, failsToStart: Bool = false,
    untilInterrupted: Bool = false, afterInterrupt: [String] = [], ignoresInterrupt: Bool = false,
    status: String? = nil, version: String? = nil, signInExitCode: Int32 = 0
  ) {
    self.lines = lines
    self.exitCode = exitCode
    self.failsToStart = failsToStart
    self.untilInterrupted = untilInterrupted
    self.afterInterrupt = afterInterrupt
    self.ignoresInterrupt = ignoresInterrupt
    self.status = status
    self.version = version
    self.signInExitCode = signInExitCode
  }

  var command: ProcessCommand? { state.withLock { $0.command } }
  /// Every command `run` was given, in order.
  var commands: [ProcessCommand] { state.withLock { $0.commands } }
  var signals: [Int32] { state.withLock { $0.signals } }

  func run(_ command: ProcessCommand, timeout: Duration?, check: Bool) async throws
    -> ProcessOutput
  {
    state.withLock {
      $0.command = command
      $0.commands.append(command)
    }
    if command.arguments.first == "auth", command.arguments.dropFirst().first != "status" {
      return ProcessOutput(
        command: command, exitCode: signInExitCode, stdout: Data(),
        stderr: Data((signInExitCode == 0 ? "" : "login failed").utf8))
    }
    if command.arguments == ["--version"], let version {
      return ProcessOutput(
        command: command, exitCode: 0, stdout: Data(version.utf8), stderr: Data())
    }
    guard let status else {
      throw CrampetError(code: .unsupported, message: "FakeClaude has no auth status")
    }
    return ProcessOutput(command: command, exitCode: 0, stdout: Data(status.utf8), stderr: Data())
  }

  func start(_ command: ProcessCommand, output: URL?, redacting redaction: SecretRedaction)
    async throws -> any RunningProcess
  {
    throw CrampetError(code: .unsupported, message: "FakeClaude only streams")
  }

  func startStreaming(_ command: ProcessCommand, errorOutput: URL?) async throws
    -> any StreamingProcess
  {
    state.withLock { $0.command = command }
    if failsToStart {
      throw CrampetError(code: .processFailed, message: "`claude` failed: no such file")
    }
    let (stream, sink) = AsyncThrowingStream.makeStream(of: String.self)
    let process = Process(lines: stream, sink: sink, owner: self)
    for line in lines { sink.yield(line) }
    if !untilInterrupted {
      sink.finish()
      process.exit.finish(exitCode)
    }
    return process
  }

  fileprivate func received(_ signal: Int32, by process: Process) {
    state.withLock { $0.signals.append(signal) }
    if signal == SIGINT, ignoresInterrupt { return }
    for line in afterInterrupt { process.sink.yield(line) }
    process.sink.finish()
    process.exit.finish(128 + signal)
  }

  fileprivate final class Process: StreamingProcess {
    let lines: AsyncThrowingStream<String, any Error>
    let sink: AsyncThrowingStream<String, any Error>.Continuation
    let exit = ExitSignal()
    private let owner: FakeClaude

    init(
      lines: AsyncThrowingStream<String, any Error>,
      sink: AsyncThrowingStream<String, any Error>.Continuation, owner: FakeClaude
    ) {
      self.lines = lines
      self.sink = sink
      self.owner = owner
    }

    var processIdentifier: Int32 { 4242 }
    var isRunning: Bool { exit.code == nil }
    func interrupt() { signal(SIGINT) }
    func terminate() { signal(SIGTERM) }
    func kill() { signal(SIGKILL) }
    func waitForExit() async -> Int32 { await exit.wait() }
    func waitForExit(timeout: Duration) async -> Int32? {
      await exit.wait(timeout: timeout, cancellable: false)
    }

    private func signal(_ number: Int32) {
      guard isRunning else { return }
      owner.received(number, by: self)
    }
  }
}
