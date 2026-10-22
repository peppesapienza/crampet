import CrampetEngine
import Foundation

/// An `AgentAccess` for previews: signed in with a Claude account, nothing saved, every action a
/// no-op.
public struct PreviewAgentAccess: AgentAccess {
  public init() {}

  public func agentSignIn() async -> AgentSignIn {
    AgentSignIn(
      claudePath: nil,
      claude: .success(
        .init(executable: URL(filePath: "/Users/me/.local/bin/claude"), version: "2.1.289")),
      hasStoredKey: false, apiKey: nil, login: .signedIn(method: "claude.ai"))
  }

  public func saveAPIKey(_ key: String) throws {}
  public func removeAPIKey() throws {}
  public func setClaudePath(_ path: URL?) throws {}
  public func signInWithClaude() async throws -> AgentSignIn { await agentSignIn() }
  public func signOutOfClaude() async throws -> AgentSignIn { await agentSignIn() }
  public func testAgentSignIn() async throws {}
}
