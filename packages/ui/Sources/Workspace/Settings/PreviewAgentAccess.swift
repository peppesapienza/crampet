import CrampetEngine
import CrampetProjects
import Foundation

/// An `AgentAccess` for previews: signed in with a Claude account in `~/.claude`, one variable
/// set, every action a no-op.
public struct PreviewAgentAccess: AgentAccess, AgentConfiguring {
  public init() {}

  public func agentSignIn(reusing previous: AgentSignIn?, refreshingShell: Bool) async
    -> AgentSignIn
  {
    AgentSignIn(
      claudePath: nil,
      claude: .success(
        .init(executable: URL(filePath: "/Users/me/.local/bin/claude"), version: "2.1.289")),
      hasStoredKey: false, apiKey: nil,
      login: .signedIn(
        method: "claude.ai", account: .init(email: "you@example.com", plan: "Claude Max")),
      variables: [
        .init(name: "AWS_PROFILE", value: "crampet-dev", isSecret: false, source: .loginShell)
      ])
  }

  public var isolatedClaudeConfigDirectory: URL {
    URL(filePath: "/Users/me/Library/Application Support/Crampet/claude")
  }

  public func saveAPIKey(_ key: String) async throws {}
  public func removeAPIKey() async throws {}
  public func setClaudePath(_ path: URL?) async throws {}
  public func setClaudeConfigDirectory(_ directory: URL?) async throws {}
  public func setAgentVariable(name: String, value: String, isSecret: Bool) async throws {}
  public func removeAgentVariable(named name: String) async throws {}
  public func claudeLoginCommand() async throws -> String {
    "'/Users/me/.local/bin/claude' auth login"
  }
  public func signInWithClaude() async throws {}
  public func signOutOfClaude() async throws {}
  public func testAgentSignIn() async throws {}

  public func setAgent(
    _ role: ProjectConfig.AgentRole, program: ProjectConfig.AgentProgram?, model: String?,
    in project: Project
  ) async throws -> Project {
    project
  }
}
