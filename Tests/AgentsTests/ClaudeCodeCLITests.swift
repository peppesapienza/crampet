import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetAgents
@testable import CrampetProcesses

/// `ClaudeCodeCLI` against a fake `claude` that replays stream-json lines.
struct ClaudeCodeCLITests {
  let directory = FileManager.default.temporaryDirectory.appending(
    path: "crampet-agents-\(UUID())", directoryHint: .isDirectory)

  func cli(_ claude: FakeClaude) -> ClaudeCodeCLI {
    ClaudeCodeCLI(
      configuration: ClaudeCodeCLI.Configuration(
        executable: URL(filePath: "/usr/local/bin/claude"),
        configDirectory: directory.appending(path: "config"),
        authentication: .apiKey("sk-test"),
        interruptGracePeriod: .milliseconds(200)),
      runner: claude, environment: ["PATH": "/usr/bin", "CLAUDECODE": "1"])
  }

  func turn(tools: Bool = true) -> ClaudeCodeCLI.Turn {
    ClaudeCodeCLI.Turn(
      prompt: "Log in",
      mcpServer: tools
        ? .init(url: URL(string: "http://127.0.0.1:1/mcp/a")!, token: "secret") : nil,
      workingDirectory: directory.appending(path: "work"))
  }

  @Test func apiKeyTurnsRunBare() throws {
    let command = try cli(FakeClaude(lines: [])).command(for: turn())
    #expect(command.arguments.starts(with: ["--bare", "-p", "Log in"]))
  }

  @Test func claudeLoginTurnsRunWithoutBareAndWithoutCredentials() throws {
    let cli = ClaudeCodeCLI(
      configuration: ClaudeCodeCLI.Configuration(
        executable: URL(filePath: "/usr/local/bin/claude"),
        configDirectory: URL(filePath: "/tmp/claude-config"), authentication: .claudeLogin),
      runner: FakeClaude(lines: []),
      environment: ["PATH": "/usr/bin", "ANTHROPIC_API_KEY": "sk-parent"])
    let command = try cli.command(for: turn())
    #expect(command.arguments.starts(with: ["-p", "Log in"]))
    #expect(
      command.environment == ["PATH": "/usr/bin", "CLAUDE_CONFIG_DIR": "/tmp/claude-config"])
  }

  @Test func runsATurnToItsResult() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(
      lines: [
        StreamLines.uiInvalidate, StreamLines.initialized, StreamLines.toolCall,
        StreamLines.toolResult, StreamLines.result,
      ])
    let events = Mutex<[ClaudeCodeEvent]>([])
    let result = try await cli(claude).run(turn()) { event in
      events.withLock { $0.append(event) }
    }

    #expect(result.text == "Done.")
    #expect(claude.command?.arguments.first == "--bare")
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
    let login = try await cli(claude).loginStatus()
    #expect(login == ClaudeCodeCLI.LoginStatus(isLoggedIn: true, method: .claudeAI))
    let command = try #require(claude.command)
    #expect(command.arguments == ["auth", "status", "--json"])
    #expect(command.environment["CLAUDE_CONFIG_DIR"] == directory.appending(path: "config").path)
  }

  @Test func noLoginHasNoMethod() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(lines: [], status: #"{"loggedIn":false,"authMethod":"none"}"#)
    #expect(
      try await cli(claude).loginStatus()
        == ClaudeCodeCLI.LoginStatus(isLoggedIn: false, method: nil))
  }

  @Test func unreadableLoginStatusIsBackendUnavailable() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(lines: [], status: "Unknown command: auth")
    let error = await #expect(throws: CrampetError.self) {
      try await cli(claude).loginStatus()
    }
    #expect(error?.code == .agentBackendUnavailable)
  }

  @Test func cancellingTheLoginCheckIsCancellation() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    // FakeClaude without a status fails the run, as a cancelled `claude auth status` would.
    let cli = cli(FakeClaude(lines: []))
    let task = Task {
      withUnsafeCurrentTask { $0?.cancel() }
      return try await cli.loginStatus()
    }
    await #expect(throws: CancellationError.self) { try await task.value }
  }

  @Test func unwritableConfigDirectoryIsACrampetError() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    try Data().write(to: directory.appending(path: "config"))  // a file where the directory goes
    let error = await #expect(throws: CrampetError.self) {
      try await cli(FakeClaude(lines: [])).run(turn(tools: false))
    }
    #expect(error?.code == .internal)
  }

  @Test func exitWithoutAResultIsBackendUnavailable() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(lines: [StreamLines.initialized], exitCode: 1)
    let error = await #expect(throws: CrampetError.self) {
      try await cli(claude).run(turn(tools: false))
    }
    #expect(error?.code == .agentBackendUnavailable)
  }

  @Test func missingExecutableIsBackendUnavailable() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(lines: [], failsToStart: true)
    let error = await #expect(throws: CrampetError.self) {
      try await cli(claude).run(turn(tools: false))
    }
    #expect(error?.code == .agentBackendUnavailable)
  }

  @Test func cancellingInterruptsAndKeepsTheFinalResult() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    // Like Claude Code: on SIGINT it reports a result for the work done so far, then exits.
    let claude = FakeClaude(
      lines: [StreamLines.initialized], untilInterrupted: true, afterInterrupt: [StreamLines.result]
    )
    let cli = cli(claude)
    let turn = turn()
    let task = Task { try await cli.run(turn) }
    try await Task.sleep(for: .milliseconds(100))
    task.cancel()

    let result = try await task.value
    #expect(result.costUSD == 0.0421)
    #expect(claude.signals == [SIGINT])
  }

  @Test func cancellingEscalatesWhenClaudeIgnoresSigint() async throws {
    defer { try? FileManager.default.removeItem(at: directory) }
    let claude = FakeClaude(lines: [], untilInterrupted: true, ignoresInterrupt: true)
    let cli = cli(claude)
    let turn = turn()
    let task = Task { try await cli.run(turn) }
    try await Task.sleep(for: .milliseconds(100))
    task.cancel()

    await #expect(throws: CancellationError.self) { try await task.value }
    #expect(claude.signals == [SIGINT, SIGTERM])
  }
}
