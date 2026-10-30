import CrampetEngine
import CrampetProjects
import Foundation

/// How agents authenticate, as the Agents screen drives it (ADR-0017). `Engine` conforms; previews
/// and tests pass fakes.
public protocol AgentAccess: Sendable {
  func agentSignIn(reusing previous: AgentSignIn?, refreshingShell: Bool) async -> AgentSignIn
  func saveAPIKey(_ key: String) async throws
  func removeAPIKey() async throws
  func setClaudePath(_ path: URL?) async throws
  func setClaudeConfigDirectory(_ directory: URL?) async throws
  /// The directory to suggest for keeping the user's own setup out of the agents.
  var isolatedClaudeConfigDirectory: URL { get }
  func setAgentVariable(name: String, value: String, isSecret: Bool) async throws
  func removeAgentVariable(named name: String) async throws
  func claudeLoginCommand() async throws -> String
  func signInWithClaude() async throws
  func signOutOfClaude() async throws
  func testAgentSignIn() async throws
}

/// Which agent and model each of a project's roles uses, in its `crampet.yaml`.
public protocol AgentConfiguring: Sendable {
  /// - Returns: The project with the new config.
  func setAgent(
    _ role: ProjectConfig.AgentRole, program: ProjectConfig.AgentProgram?, model: String?,
    in project: Project
  ) async throws -> Project
}
