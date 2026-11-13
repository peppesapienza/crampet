import CrampetPrimitives
import Foundation
import Synchronization

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

/// Replays canned output instead of running processes, and records every command.
final class FakeProcessRunner: ProcessRunning {
  struct Reply: Sendable {
    var exitCode: Int32 = 0
    var stdout = ""
    var stderr = ""
  }

  typealias Responder = @Sendable (ProcessCommand) throws -> Reply
  typealias Starter = @Sendable (ProcessCommand, URL?) throws -> any RunningProcess

  private let recorded = Mutex<[ProcessCommand]>([])
  private let recordedRedactions = Mutex<[SecretRedaction]>([])
  private let responder: Responder
  private let starter: Starter?

  init(responder: @escaping Responder = { _ in Reply() }) {
    self.responder = responder
    self.starter = nil
  }

  init(starter: @escaping Starter) {
    self.responder = { _ in Reply() }
    self.starter = starter
  }

  var commands: [ProcessCommand] { recorded.withLock { $0 } }
  /// What each `start` was asked to redact from its output.
  var redactions: [SecretRedaction] { recordedRedactions.withLock { $0 } }

  /// Arguments after `xcrun`, e.g. `["simctl", "boot", "…"]`.
  var xcrunArguments: [[String]] { commands.map(\.arguments) }

  func run(_ command: ProcessCommand, timeout: Duration?, check: Bool) async throws
    -> ProcessOutput
  {
    recorded.withLock { $0.append(command) }
    let reply = try responder(command)
    let output = ProcessOutput(
      command: command, exitCode: reply.exitCode, stdout: Data(reply.stdout.utf8),
      stderr: Data(reply.stderr.utf8))
    if check, !output.succeeded { throw output.failure }
    return output
  }

  func start(_ command: ProcessCommand, output: URL?, redacting redaction: SecretRedaction) throws
    -> any RunningProcess
  {
    recorded.withLock { $0.append(command) }
    recordedRedactions.withLock { $0.append(redaction) }
    guard let starter else { throw CrampetError(code: .unsupported, message: "no starter") }
    return try starter(command, output)
  }

  func startStreaming(_ command: ProcessCommand, errorOutput: URL?) throws
    -> any StreamingProcess
  {
    recorded.withLock { $0.append(command) }
    throw CrampetError(code: .unsupported, message: "no streaming in this fake")
  }
}

/// A `RunningProcess` that exits when its `exit` finishes, or with `128 + n` on signal `n` (after
/// `onSignal`).
final class FakeRunningProcess: RunningProcess {
  let exit: ExitSignal
  private let onSignal: @Sendable (Int32) -> Void

  init(exit: ExitSignal = ExitSignal(), onSignal: @escaping @Sendable (Int32) -> Void = { _ in }) {
    self.exit = exit
    self.onSignal = onSignal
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
    onSignal(number)
    exit.finish(128 + number)
  }
}
