import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetAgents

struct ClaudeCodeConfigurationTests {
  @Test func loginCommandSetsTheConfigDirectory() {
    let configuration = ClaudeCodeCLI.Configuration(
      executable: URL(filePath: "/usr/local/bin/claude"),
      configDirectory: URL(filePath: "/tmp/claude-config"), authentication: .claudeLogin)
    #expect(
      configuration.loginCommand
        == "CLAUDE_CONFIG_DIR='/tmp/claude-config' '/usr/local/bin/claude' auth login")
  }

  @Test func withoutAConfigDirectoryClaudeUsesItsOwnSetup() throws {
    let configuration = ClaudeCodeCLI.Configuration(
      executable: URL(filePath: "/usr/local/bin/claude"), configDirectory: nil,
      authentication: .claudeLogin)
    #expect(configuration.environment(inheriting: ["PATH": "/usr/bin"]) == ["PATH": "/usr/bin"])
    #expect(configuration.loginCommand == "'/usr/local/bin/claude' auth login")
  }

  @Test func loginCommandQuotesApostrophes() {
    let configuration = ClaudeCodeCLI.Configuration(
      executable: URL(filePath: "/Users/o'brien/.local/bin/claude"),
      configDirectory: URL(filePath: "/Users/o'brien/claude"), authentication: .claudeLogin)
    #expect(
      configuration.loginCommand
        == #"CLAUDE_CONFIG_DIR='/Users/o'\''brien/claude' '/Users/o'\''brien/.local/bin/claude' auth login"#
    )
  }

  @Test func environmentKeepsOnlyTheBasicsAndAddsCredentials() {
    let configuration = ClaudeCodeCLI.Configuration(
      executable: URL(filePath: "/usr/local/bin/claude"),
      configDirectory: URL(filePath: "/tmp/claude-config"),
      authentication: .apiKey("sk-test"))
    let environment = configuration.environment(inheriting: [
      "PATH": "/usr/bin", "HOME": "/Users/me", "LANG": "en_AU.UTF-8",
      "ANTHROPIC_BASE_URL": "http://127.0.0.1:1234", "CLAUDECODE": "1",
      "CLAUDE_CODE_SESSION_ID": "parent", "ANTHROPIC_API_KEY": "sk-parent",
    ])
    #expect(
      environment == [
        "PATH": "/usr/bin", "HOME": "/Users/me", "LANG": "en_AU.UTF-8",
        "ANTHROPIC_API_KEY": "sk-test", "CLAUDE_CONFIG_DIR": "/tmp/claude-config",
      ])
  }

  typealias Authentication = ClaudeCodeCLI.Configuration.Authentication

  @Test func theEnvironmentsKeyComesBeforeTheKeychainsAndTheLogin() {
    #expect(
      Authentication(environment: ["ANTHROPIC_API_KEY": "sk-env"], storedKey: "sk-kc")
        == .apiKey("sk-env"))
    #expect(Authentication(environment: [:], storedKey: "sk-kc") == .apiKey("sk-kc"))
    #expect(
      Authentication(environment: ["ANTHROPIC_API_KEY": ""], storedKey: "sk-kc") == .apiKey("sk-kc")
    )
    #expect(Authentication(environment: [:], storedKey: "") == .claudeLogin)
    #expect(Authentication(environment: [:], storedKey: nil) == .claudeLogin)
  }

  @Test func theSettingsPathIsUsedInsteadOfPATH() throws {
    let configuration = try ClaudeCodeCLI.Configuration(
      environment: ["PATH": "/nowhere"], executable: URL(filePath: "/usr/bin/true"),
      storedKey: "sk-kc")
    #expect(configuration.executable.path == "/usr/bin/true")
    #expect(configuration.authentication == .apiKey("sk-kc"))
  }

  @Test func aSettingsPathThatIsntAProgramIsUnavailableEvenWhenPATHHasClaude() {
    let error = #expect(throws: CrampetError.self) {
      try ClaudeCodeCLI.Configuration(
        environment: ["PATH": "/usr/bin"], executable: URL(filePath: "/nowhere/claude"))
    }
    #expect(error?.code == .agentBackendUnavailable)
    #expect(error?.message == "/nowhere/claude isn't a program")
  }
}
