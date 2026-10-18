import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetProcesses

struct ProcessRunnerTests {
  let runner = ProcessRunner(killGracePeriod: .seconds(2))

  @Test func capturesStdoutAndStderr() async throws {
    let output = try await runner.run(Self.tool("/bin/sh", "-c", "echo out; echo err >&2"))
    #expect(output.exitCode == 0)
    #expect(output.stdoutText == "out\n")
    #expect(output.stderrText == "err\n")
  }

  @Test func echo() async throws {
    let output = try await runner.run(Self.tool("/bin/echo", "hello", "world"))
    #expect(output.stdoutText == "hello world\n")
  }

  @Test func nonZeroExitThrowsWhenChecked() async throws {
    let command = Self.tool("/bin/sh", "-c", "echo boom >&2; exit 3")
    let error = await #expect(throws: CrampetError.self) { try await runner.run(command) }
    #expect(error?.code == .processFailed)
    #expect(error?.message.contains("status 3: boom") == true)

    let output = try await runner.run(command, timeout: nil, check: false)
    #expect(output.exitCode == 3)
    #expect(!output.succeeded)
  }

  @Test func mergesEnvironmentAndSetsTheWorkingDirectory() async throws {
    var command = Self.tool("/bin/sh", "-c", #"echo "$CRAMPET_TEST_VAR:$HOME:$(pwd -P)""#)
    command.environment = ["CRAMPET_TEST_VAR": "42"]
    command.currentDirectory = URL(filePath: "/private/tmp")
    let output = try await runner.run(command)
    let home = ProcessInfo.processInfo.environment["HOME"] ?? ""
    #expect(output.stdoutText == "42:\(home):/private/tmp\n")
  }

  @Test func canReplaceTheEnvironment() async throws {
    let command = ProcessCommand(
      URL(filePath: "/usr/bin/env"), environment: ["ONLY": "this"], inheritsEnvironment: false)
    #expect(try await runner.run(command).stdoutText == "ONLY=this\n")
  }

  @Test func largeOutputDoesNotDeadlock() async throws {
    // Well past a pipe buffer (64 KB) on both streams.
    let output = try await runner.run(
      Self.tool("/bin/sh", "-c", "head -c 1000000 /dev/zero; head -c 300000 /dev/zero >&2"),
      timeout: .seconds(20))
    #expect(output.stdout.count == 1_000_000)
    #expect(output.stderr.count == 300_000)
  }

  @Test func timeoutStopsTheChildAndThrows() async throws {
    let clock = ContinuousClock()
    let start = clock.now
    let error = await #expect(throws: CrampetError.self) {
      try await runner.run(Self.tool("/bin/sleep", "30"), timeout: .milliseconds(300))
    }
    #expect(error?.code == .timeout)
    #expect(clock.now - start < .seconds(5))
  }

  @Test func timeoutEscalatesToSigkill() async throws {
    let clock = ContinuousClock()
    let start = clock.now
    let command = Self.tool("/bin/sh", "-c", "trap '' TERM; while true; do sleep 0.1; done")
    let error = await #expect(throws: CrampetError.self) {
      try await ProcessRunner(killGracePeriod: .milliseconds(300)).run(
        command, timeout: .milliseconds(200))
    }
    #expect(error?.code == .timeout)
    #expect(clock.now - start < .seconds(5))
  }

  @Test func cancellationStopsTheChild() async throws {
    let clock = ContinuousClock()
    let start = clock.now
    let task = Task { try await runner.run(Self.tool("/bin/sleep", "30")) }
    try await Task.sleep(for: .milliseconds(200))
    task.cancel()
    await #expect(throws: CancellationError.self) { try await task.value }
    #expect(clock.now - start < .seconds(5))
  }

  @Test func missingExecutableIsProcessFailed() async throws {
    let error = await #expect(throws: CrampetError.self) {
      try await runner.run(Self.tool("/nonexistent/tool"))
    }
    #expect(error?.code == .processFailed)
  }

  @Test func startedProcessWritesToItsLogAndCanBeStopped() async throws {
    let log = FileManager.default.temporaryDirectory.appending(path: "crampet-\(UUID()).log")
    defer { try? FileManager.default.removeItem(at: log) }

    let child = try await runner.start(
      Self.tool("/bin/sh", "-c", "echo started; echo oops >&2; exec sleep 30"), output: log)
    #expect(child.isRunning)
    #expect(await child.waitForExit(timeout: .milliseconds(300)) == nil)

    child.terminate()
    #expect(await child.waitForExit() == 128 + SIGTERM)
    #expect(!child.isRunning)
    #expect(await child.waitForExit(timeout: .seconds(1)) == 128 + SIGTERM)
    #expect(try String(contentsOf: log, encoding: .utf8) == "started\noops\n")
  }

  /// A terminal's Ctrl-C goes to its foreground process group: crampet's, which children leave.
  @Test func childrenRunInAProcessGroupOfTheirOwn() async throws {
    let output = try await runner.run(Self.tool("/bin/sh", "-c", "ps -o pgid= -p $$"))
    let group = Int32(output.stdoutText.trimmingCharacters(in: .whitespacesAndNewlines))
    #expect(group != nil && group != getpgrp())
  }

  @Test func startedProcessReportsItsExitCode() async throws {
    let child = try await runner.start(Self.tool("/bin/sh", "-c", "exit 7"), output: nil)
    #expect(await child.waitForExit() == 7)
  }

  @Test func interruptSendsSigint() async throws {
    let child = try await runner.start(Self.tool("/bin/sleep", "30"), output: nil)
    child.interrupt()
    #expect(await child.waitForExit() == 128 + SIGINT)
  }

  @Test func stoppingEndsAtSigintWhenTheChildListens() async throws {
    let child = try await runner.start(Self.tool("/bin/sleep", "30"), output: nil)
    await child.stopEscalating(interruptGrace: .seconds(5))
    #expect(await child.waitForExit() == 128 + SIGINT)
  }

  @Test func stoppingEscalatesToSigtermThenSigkill() async throws {
    let ignoresInterrupt = try await Self.startTrapping("INT")
    await ignoresInterrupt.stopEscalating(interruptGrace: .milliseconds(200))
    #expect(await ignoresInterrupt.waitForExit() == 128 + SIGTERM)

    let ignoresBoth = try await Self.startTrapping("INT TERM")
    await ignoresBoth.stopEscalating(
      interruptGrace: .milliseconds(200), terminateGrace: .milliseconds(200))
    #expect(await ignoresBoth.waitForExit() == 128 + SIGKILL)
  }

  @Test func streamedProcessDeliversStdoutLinesAndLogsStderr() async throws {
    let errors = FileManager.default.temporaryDirectory.appending(path: "crampet-\(UUID()).log")
    defer { try? FileManager.default.removeItem(at: errors) }

    // U+2028 is valid unescaped inside a JSON string, so it must not split a line.
    let script = #"printf '{"a":1}\n{"b":"x\342\200\250y"}\n'; echo oops >&2; printf 'tail'"#
    let child = try await runner.startStreaming(
      Self.tool("/bin/sh", "-c", script), errorOutput: errors)
    var lines: [String] = []
    for try await line in child.lines { lines.append(line) }

    #expect(lines == [#"{"a":1}"#, "{\"b\":\"x\u{2028}y\"}", "tail"])
    #expect(await child.waitForExit() == 0)
    #expect(try String(contentsOf: errors, encoding: .utf8) == "oops\n")
  }

  @Test func streamedProcessStopsOnInterrupt() async throws {
    let child = try await runner.startStreaming(
      Self.tool("/bin/sh", "-c", "echo ready; exec sleep 30"), errorOutput: nil)
    var iterator = child.lines.makeAsyncIterator()
    #expect(try await iterator.next() == "ready")

    child.interrupt()
    #expect(await child.waitForExit() == 128 + SIGINT)
    #expect(try await iterator.next() == nil)
  }

  @Test func streamedLineOverTheLimitFailsAndStopsTheChild() async throws {
    let child = try await ProcessRunner(outputLimit: 1024).startStreaming(
      Self.tool("/bin/sh", "-c", "head -c 4096 /dev/zero | tr '\\0' x; echo; exec sleep 30"),
      errorOutput: nil)
    let error = await #expect(throws: CrampetError.self) {
      for try await _ in child.lines {}
    }
    #expect(error?.code == .processFailed)
    #expect(await child.waitForExit(timeout: .seconds(5)) == 128 + SIGTERM)
  }

  @Test func commandDescriptionQuotesArgumentsWithSpaces() {
    let command = Self.tool("/usr/bin/xcrun", "simctl", "install", "U", "/tmp/My App.app", "")
    #expect(command.description == "xcrun simctl install U '/tmp/My App.app' ''")
  }

  // MARK: - Helpers

  static func tool(_ path: String, _ arguments: String...) -> ProcessCommand {
    ProcessCommand(URL(filePath: path), arguments)
  }

  /// A shell that ignores `signals`, returned once its trap is set.
  static func startTrapping(_ signals: String) async throws -> any StreamingProcess {
    let child = try await ProcessRunner().startStreaming(
      tool("/bin/sh", "-c", "trap '' \(signals); echo ready; while true; do sleep 0.1; done"),
      errorOutput: nil)
    for try await line in child.lines where line == "ready" { break }
    return child
  }
}
