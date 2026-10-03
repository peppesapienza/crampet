import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetAgents
@testable import CrampetProcesses

/// `ClaudeCodeBackend` against a fake `claude` that replays stream-json lines.
struct ClaudeCodeBackendTests {
  let directory = FileManager.default.temporaryDirectory.appending(
    path: "crampet-agents-\(UUID())", directoryHint: .isDirectory)

  func backend(_ claude: FakeClaude) -> ClaudeCodeBackend<FakeClaude> {
    ClaudeCodeBackend(
      configuration: ClaudeCodeConfiguration(
        executable: URL(filePath: "/usr/local/bin/claude"),
        configDirectory: directory.appending(path: "config"),
        authentication: .apiKey("sk-test"),
        interruptGracePeriod: .milliseconds(200)),
      runner: claude, environment: ["PATH": "/usr/bin", "CLAUDECODE": "1"])
  }

  func turn(tools: Bool = true) -> ClaudeCodeTurn {
    ClaudeCodeTurn(
      prompt: "Log in",
      mcpServer: tools
        ? .init(url: URL(string: "http://127.0.0.1:1/mcp/a")!, token: "secret") : nil,
      workingDirectory: directory.appending(path: "work"))
  }

  @Test func runsATurnToItsResult() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(
      lines: [
        StreamLines.uiInvalidate, StreamLines.initialized, StreamLines.toolCall,
        StreamLines.toolResult, StreamLines.result,
      ])
    let events = Mutex<[ClaudeCodeEvent]>([])
    let result = try await backend(claude).run(turn()) { event in
      events.withLock { $0.append(event) }
    }

    #expect(result.text == "Done.")
    #expect(events.withLock { $0.count } == 5)
    let command = try #require(claude.command)
    #expect(!command.inheritsEnvironment)
    #expect(command.environment["CLAUDECODE"] == nil)
    #expect(command.environment["CLAUDE_CONFIG_DIR"] == directory.appending(path: "config").path)
    #expect(command.currentDirectory == directory.appending(path: "work"))

    let config = directory.appending(path: "work/.crampet-mcp.json")
    let attributes = try FileManager.default.attributesOfItem(atPath: config.path)
    #expect(attributes[.posixPermissions] as? Int == 0o600)
    #expect(try String(contentsOf: config, encoding: .utf8).contains("Bearer secret"))
  }

  @Test func readsTheLoginOfItsConfigDirectory() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(
      lines: [],
      status: #"{"loggedIn":true,"authMethod":"claude.ai","configDirectory":"/x","email":"a@b.c"}"#)
    let login = try await backend(claude).login()
    #expect(login == ClaudeCodeLogin(isLoggedIn: true, method: "claude.ai"))
    let command = try #require(claude.command)
    #expect(command.arguments == ["auth", "status", "--json"])
    #expect(command.environment["CLAUDE_CONFIG_DIR"] == directory.appending(path: "config").path)
  }

  @Test func exitWithoutAResultIsBackendUnavailable() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(lines: [StreamLines.initialized], exitCode: 1)
    let error = await #expect(throws: CrampetError.self) {
      try await backend(claude).run(turn(tools: false))
    }
    #expect(error?.code == .agentBackendUnavailable)
  }

  @Test func missingExecutableIsBackendUnavailable() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(lines: [], failsToStart: true)
    let error = await #expect(throws: CrampetError.self) {
      try await backend(claude).run(turn(tools: false))
    }
    #expect(error?.code == .agentBackendUnavailable)
  }

  @Test func cancellingInterruptsAndKeepsTheFinalResult() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    // Like Claude Code: on SIGINT it reports a result for the work done so far, then exits.
    let claude = FakeClaude(
      lines: [StreamLines.initialized], untilInterrupted: true, afterInterrupt: [StreamLines.result]
    )
    let backend = backend(claude)
    let turn = turn()
    let task = Task { try await backend.run(turn) }
    try await Task.sleep(for: .milliseconds(100))
    task.cancel()

    let result = try await task.value
    #expect(result.costUSD == 0.0421)
    #expect(claude.signals == [SIGINT])
  }

  @Test func cancellingEscalatesWhenClaudeIgnoresSigint() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(lines: [], untilInterrupted: true, ignoresInterrupt: true)
    let backend = backend(claude)
    let turn = turn()
    let task = Task { try await backend.run(turn) }
    try await Task.sleep(for: .milliseconds(100))
    task.cancel()

    await #expect(throws: CancellationError.self) { try await task.value }
    #expect(claude.signals == [SIGINT, SIGTERM])
  }
}

/// A `claude` that prints `lines`, then exits, or waits for a signal first.
final class FakeClaude: ProcessRunning {
  private struct State {
    var command: ProcessCommand?
    var signals: [Int32] = []
  }

  private let lines: [String]
  private let exitCode: Int32
  private let failsToStart: Bool
  private let untilInterrupted: Bool
  private let afterInterrupt: [String]
  private let ignoresInterrupt: Bool
  private let status: String?
  private let state = Mutex(State())

  init(
    lines: [String], exitCode: Int32 = 0, failsToStart: Bool = false,
    untilInterrupted: Bool = false, afterInterrupt: [String] = [], ignoresInterrupt: Bool = false,
    status: String? = nil
  ) {
    self.lines = lines
    self.exitCode = exitCode
    self.failsToStart = failsToStart
    self.untilInterrupted = untilInterrupted
    self.afterInterrupt = afterInterrupt
    self.ignoresInterrupt = ignoresInterrupt
    self.status = status
  }

  var command: ProcessCommand? { state.withLock { $0.command } }
  var signals: [Int32] { state.withLock { $0.signals } }

  func run(_ command: ProcessCommand, timeout: Duration?, check: Bool) async throws
    -> ProcessOutput
  {
    state.withLock { $0.command = command }
    guard let status else {
      throw CrampetError(code: .unsupported, message: "FakeClaude has no auth status")
    }
    return ProcessOutput(command: command, exitCode: 0, stdout: Data(status.utf8), stderr: Data())
  }

  func start(_ command: ProcessCommand, output: URL?) async throws -> any RunningProcess {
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
