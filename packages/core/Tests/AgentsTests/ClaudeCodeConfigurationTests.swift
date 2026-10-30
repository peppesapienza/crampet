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

  @Test func aCloudProviderComesBeforeAnyKey() {
    let bedrock = ["CLAUDE_CODE_USE_BEDROCK": "1", "AWS_REGION": "eu-west-1", "OTHER": "x"]
    #expect(
      Authentication(environment: bedrock.merging(["ANTHROPIC_API_KEY": "sk"]) { $1 })
        == .cloudProvider([
          "CLAUDE_CODE_USE_BEDROCK": "1", "AWS_REGION": "eu-west-1", "ANTHROPIC_API_KEY": "sk",
        ]))
    #expect(Authentication(environment: bedrock).cloudProvider == .bedrock)
    #expect(
      Authentication(environment: ["CLAUDE_CODE_USE_VERTEX": "true"]).cloudProvider == .vertex)
    #expect(Authentication(environment: ["CLAUDE_CODE_USE_BEDROCK": "0"]) == .claudeLogin)
  }

  @Test func onlyAgentVariablesAreTakenFromElsewhere() {
    #expect(ClaudeCodeCLI.isAgentVariable("ANTHROPIC_API_KEY"))
    #expect(ClaudeCodeCLI.isAgentVariable("AWS_SECRET_ACCESS_KEY"))
    #expect(ClaudeCodeCLI.isAgentVariable("CLOUD_ML_REGION"))
    #expect(!ClaudeCodeCLI.isAgentVariable("ANTHROPIC_BASE_URL"), "a parent session's")
    #expect(!ClaudeCodeCLI.isAgentVariable("GITHUB_TOKEN"))
  }

  @Test func variablesAreAddedAndTheAuthenticationsComeLast() {
    let configuration = ClaudeCodeCLI.Configuration(
      executable: URL(filePath: "/usr/local/bin/claude"), authentication: .apiKey("sk-key"),
      variables: ["ANTHROPIC_BASE_URL": "https://gw", "ANTHROPIC_API_KEY": "sk-variable"])
    let environment = configuration.environment(inheriting: ["PATH": "/usr/bin", "SECRET": "x"])
    #expect(
      environment == [
        "PATH": "/usr/bin", "ANTHROPIC_BASE_URL": "https://gw", "ANTHROPIC_API_KEY": "sk-key",
      ])
  }

  @Test func printingTheConfigurationShowsNoVariableValues() {
    let configuration = ClaudeCodeCLI.Configuration(
      executable: URL(filePath: "/usr/local/bin/claude"), authentication: .apiKey("sk-key"),
      variables: ["AWS_SECRET_ACCESS_KEY": "aws-secret"])
    var dumped = ""
    dump(configuration, to: &dumped)
    for text in ["\(configuration)", String(reflecting: configuration), dumped] {
      #expect(text.contains("AWS_SECRET_ACCESS_KEY"))
      #expect(!text.contains("aws-secret") && !text.contains("sk-key"), "\(text)")
    }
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
