import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetAgents
@testable import CrampetProcesses

/// Signing in and out through `claude auth login` and `claude auth logout`, against a fake `claude`.
struct ClaudeCodeSignInTests {
  static let loggedIn = #"{"loggedIn":true,"authMethod":"claude.ai"}"#

  func cli(_ claude: FakeClaude) -> ClaudeCodeCLI {
    ClaudeCodeCLI(
      configuration: .init(
        executable: URL(filePath: "/usr/local/bin/claude"),
        configDirectory: FileManager.default.temporaryDirectory.appending(
          path: "crampet-signin-\(UUID())", directoryHint: .isDirectory),
        authentication: .claudeLogin),
      runner: claude, environment: ["PATH": "/usr/bin"])
  }

  @Test func signingInReportsTheLoginItMade() async throws {
    let claude = FakeClaude(lines: [], status: Self.loggedIn)
    let login = try await cli(claude).signIn()
    #expect(login == ClaudeCodeCLI.LoginStatus(isLoggedIn: true, method: .claudeAI))
    #expect(
      claude.commands.map(\.arguments) == [["auth", "login"], ["auth", "status", "--json"]])
    let environment = try #require(claude.commands.first?.environment)
    #expect(environment["CLAUDE_CONFIG_DIR"]?.contains("crampet-signin-") == true)
    #expect(environment["ANTHROPIC_API_KEY"] == nil)
  }

  @Test func aSignInThatFailsSaysWhy() async throws {
    let claude = FakeClaude(lines: [], status: Self.loggedIn, signInExitCode: 1)
    let cli = cli(claude)
    let error = await #expect(throws: CrampetError.self) { try await cli.signIn() }
    #expect(error?.code == .agentBackendUnavailable)
    #expect(error?.message == "`claude auth login` exited with status 1: login failed")
    #expect(error?.hint?.contains(cli.configuration.loginCommand) == true)
    #expect(claude.commands.count == 1, "no status after a failed sign-in")
  }

  @Test func signingOutRunsLogout() async throws {
    let claude = FakeClaude(lines: [], status: Self.loggedIn)
    try await cli(claude).signOut()
    #expect(claude.commands.map(\.arguments) == [["auth", "logout"]])
  }

  @Test func aSignOutThatFailsSaysWhy() async throws {
    let claude = FakeClaude(lines: [], signInExitCode: 1)
    let cli = cli(claude)
    let error = await #expect(throws: CrampetError.self) { try await cli.signOut() }
    #expect(error?.message == "`claude auth logout` exited with status 1: login failed")
  }
}
