import CrampetPrimitives
import Foundation
import Subprocess
import System

/// A long-running child.
///
/// swift-subprocess only hands out an `Execution` inside `run`'s body, so the body stays open for
/// the child's lifetime: it drains stdout (into a log file or into `lines`) and applies the signals
/// sent through `signals`. Stdout ends when the child exits, which ends the body and the run.
final class SubprocessChild: StreamingProcess {
  let processIdentifier: Int32
  let lines: AsyncThrowingStream<String, any Error>
  private let signals: AsyncStream<Signal>.Continuation
  private let exit: ExitSignal

  private init(
    processIdentifier: Int32, lines: AsyncThrowingStream<String, any Error>,
    signals: AsyncStream<Signal>.Continuation, exit: ExitSignal
  ) {
    self.processIdentifier = processIdentifier
    self.lines = lines
    self.signals = signals
    self.exit = exit
  }

  /// Starts a child whose stdout and stderr are copied to `log`, redacted unless `redaction` is
  /// empty; `lines` is empty.
  static func start(
    _ command: ProcessCommand, _ configuration: Configuration, log: URL?,
    redaction: SecretRedaction
  ) async throws -> SubprocessChild {
    let output = try log.map(FileHandle.init(truncatingForWritingTo:))
    return try await launch(command, lines: AsyncThrowingStream { $0.finish() }) {
      pending, spawned in
      defer { try? output?.close() }
      return try await Subprocess.run(
        configuration, input: .none, output: .sequence, error: .combinedWithOutput
      ) { execution in
        spawned(execution.processIdentifier.value)
        await execution.forwarding(pending) {
          var redacting = redaction.isEmpty ? nil : RedactingLog(redaction)
          do {
            for try await buffer in execution.standardOutput {
              buffer.withUnsafeBytes { bytes in
                let data = redacting?.write(bytes) ?? Data(bytes)
                try? output?.write(contentsOf: data)
              }
            }
          } catch {}
          if let rest = redacting?.finish() { try? output?.write(contentsOf: rest) }
        }
      }.terminationStatus
    }
  }

  /// Starts a child whose stdout is split into `lines` and whose stderr goes to `errorLog`.
  ///
  /// A line longer than `maxLineLength` fails `lines` and stops the child with SIGTERM: nothing
  /// would drain stdout any more, so the child would block on a full pipe.
  static func startStreaming(
    _ command: ProcessCommand, _ configuration: Configuration, errorLog: URL?, maxLineLength: Int
  ) async throws -> SubprocessChild {
    let errors = try FileDescriptor.open(
      FilePath(errorLog?.path ?? "/dev/null"), .writeOnly,
      options: errorLog == nil ? [] : [.create, .truncate], permissions: .ownerReadWrite)
    let (lines, sink) = AsyncThrowingStream.makeStream(of: String.self)
    return try await launch(command, lines: lines) { pending, spawned in
      try await Subprocess.run(
        configuration, input: .none, output: .sequence,
        error: .fileDescriptor(errors, closeAfterSpawningProcess: true)
      ) { execution in
        spawned(execution.processIdentifier.value)
        await execution.forwarding(pending) {
          do {
            for try await line in execution.standardOutput.strings(
              separatedBy: .unicodeScalarSequence(["\n"]),
              bufferingPolicy: .maxLineLength(maxLineLength))
            {
              sink.yield(line)
            }
            sink.finish()
          } catch {
            sink.finish(
              throwing: CrampetError(
                code: .processFailed, message: "Can't read the output of `\(command)`: \(error)"))
            try? execution.send(signal: .terminate)
          }
        }
      }.terminationStatus
    }
  }

  /// Runs `run` in a detached task and returns once it reports the child's pid. `run` gets the
  /// signals to forward and the callback that reports the pid.
  private static func launch(
    _ command: ProcessCommand,
    lines: AsyncThrowingStream<String, any Error>,
    _ run:
      @escaping @Sendable (
        _ pending: AsyncStream<Signal>, _ spawned: @escaping @Sendable (Int32) -> Void
      ) async throws -> TerminationStatus
  ) async throws -> SubprocessChild {
    let (pending, signals) = AsyncStream.makeStream(of: Signal.self)
    let (spawned, spawn) = AsyncThrowingStream.makeStream(of: Int32.self)
    let exit = ExitSignal()

    // Owns the child for its whole life; this call returns as soon as it has spawned.
    Task {
      do {
        let status = try await ProcessRunner.launching(command) {
          try await run(pending) { pid in
            spawn.yield(pid)
            spawn.finish()
          }
        }
        exit.finish(status.exitCode)
      } catch {
        spawn.finish(throwing: error)
        exit.finish(-1)  // never spawned, or lost track of it
      }
    }

    for try await pid in spawned {
      return SubprocessChild(processIdentifier: pid, lines: lines, signals: signals, exit: exit)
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

extension Execution {
  /// Runs `body` while applying the signals from `pending`; forwarding stops when `body` returns.
  fileprivate func forwarding(_ pending: AsyncStream<Signal>, while body: () async -> Void) async {
    await withTaskGroup(of: Void.self) { group in
      group.addTask {
        for await signal in pending { try? self.send(signal: signal) }
      }
      await body()
      group.cancelAll()
    }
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
