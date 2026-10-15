import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetAgents
@testable import CrampetProcesses

/// What `doctor` asks Claude Code: `version()` and `checkAuthentication()`, against a fake
/// `claude`.
final class ClaudeCodeChecksTests {
  let directory = FileManager.default.temporaryDirectory.appending(
    path: "crampet-checks-\(UUID())", directoryHint: .isDirectory)

  deinit {
    try? FileManager.default.removeItem(at: directory)
  }

  func cli(
    _ claude: FakeClaude,
    authentication: ClaudeCodeCLI.Configuration.Authentication = .claudeLogin
  ) -> ClaudeCodeCLI {
    ClaudeCodeCLI(
      configuration: ClaudeCodeCLI.Configuration(
        executable: URL(filePath: "/usr/local/bin/claude"),
        configDirectory: directory.appending(path: "config"), authentication: authentication,
        interruptGracePeriod: .milliseconds(200)),
      runner: claude, environment: ["PATH": "/usr/bin"])
  }

  static let loggedIn = #"{"loggedIn":true,"authMethod":"claude.ai"}"#

  @Test func versionIsTheFirstWord() async throws {
    let claude = FakeClaude(lines: [], version: "2.1.289 (Claude Code)\n")
    #expect(try await cli(claude).version() == "2.1.289")
  }

  @Test func versionThatIsntOneIsBackendUnavailable() async throws {
    let claude = FakeClaude(lines: [], version: "Usage: claude [options]")
    let error = await #expect(throws: CrampetError.self) { try await self.cli(claude).version() }
    #expect(error?.code == .agentBackendUnavailable)
  }

  @Test func claudeThatDoesntRunHasNoVersion() async throws {
    let error = await #expect(throws: CrampetError.self) {
      try await self.cli(FakeClaude(lines: [])).version()
    }
    #expect(error?.code == .agentBackendUnavailable)
    #expect(error?.hint == "Install Claude Code, or check it runs")
  }

  @Test func anAPIKeyInTheEnvironmentComesFirst() {
    typealias Authentication = ClaudeCodeCLI.Configuration.Authentication
    #expect(Authentication(environment: ["ANTHROPIC_API_KEY": "sk-1"]) == .apiKey("sk-1"))
    #expect(Authentication(environment: ["ANTHROPIC_API_KEY": ""]) == .claudeLogin)
    #expect(Authentication(environment: [:]) == .claudeLogin)
  }

  @Test func aLoginThatAnswersPasses() async throws {
    let claude = FakeClaude(
      lines: [StreamLines.initialized, StreamLines.result], status: Self.loggedIn)
    let login = try await cli(claude).checkAuthentication()
    #expect(login == ClaudeCodeCLI.LoginStatus(isLoggedIn: true, method: .claudeAI))
    let command = try #require(claude.command)
    #expect(command.arguments.starts(with: ["-p", "Answer with the single word OK."]))
    #expect(command.arguments.contains("haiku"))
  }

  @Test func anAPIKeyIsCheckedWithoutAuthStatus() async throws {
    let claude = FakeClaude(lines: [StreamLines.initialized, StreamLines.result])
    #expect(try await cli(claude, authentication: .apiKey("sk-test")).checkAuthentication() == nil)
    #expect(claude.command?.arguments.first == "--bare")
  }

  @Test func noLoginSaysHowToSignInWithoutARequest() async throws {
    let claude = FakeClaude(lines: [StreamLines.result], status: #"{"loggedIn":false}"#)
    let cli = cli(claude)
    let error = await #expect(throws: CrampetError.self) { try await cli.checkAuthentication() }
    #expect(error?.code == .agentBackendUnavailable)
    #expect(error?.hint?.contains(cli.configuration.loginCommand) == true)
    #expect(claude.command?.arguments == ["auth", "status", "--json"])
  }

  /// S5, finding 4: `auth status` says logged in, but the login has expired.
  @Test func anExpiredLoginSaysToSignInAgain() async throws {
    let claude = FakeClaude(lines: [StreamLines.notLoggedIn], status: Self.loggedIn)
    let cli = cli(claude)
    let error = await #expect(throws: CrampetError.self) { try await cli.checkAuthentication() }
    #expect(error?.code == .agentBackendUnavailable)
    #expect(error?.message.contains("Not logged in") == true)
    #expect(error?.hint == "Sign in again with `\(cli.configuration.loginCommand)`")
  }

  @Test func aRejectedAPIKeySaysToCheckIt() async throws {
    let claude = FakeClaude(lines: [StreamLines.notLoggedIn])
    let error = await #expect(throws: CrampetError.self) {
      try await self.cli(claude, authentication: .apiKey("sk-bad")).checkAuthentication()
    }
    #expect(error?.hint?.hasPrefix("Check ANTHROPIC_API_KEY") == true)
  }

  @Test func aRequestThatHangsTimesOutAndIsInterrupted() async throws {
    let claude = FakeClaude(lines: [], untilInterrupted: true, status: Self.loggedIn)
    let error = await #expect(throws: CrampetError.self) {
      try await self.cli(claude).checkAuthentication(timeout: .milliseconds(100))
    }
    #expect(error?.code == .timeout)
    #expect(claude.signals.first == SIGINT)
  }
}
