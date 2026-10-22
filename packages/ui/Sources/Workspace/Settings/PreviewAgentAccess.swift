import CrampetEngine
import Foundation

/// An `AgentAccess` for previews: signed in with a Claude account, nothing saved, every action a
/// no-op.
public struct PreviewAgentAccess: AgentAccess {
  public init() {}

  public func agentSignIn(reusing previous: AgentSignIn?) async -> AgentSignIn {
    AgentSignIn(
      claudePath: nil,
      claude: .success(
        .init(executable: URL(filePath: "/Users/me/.local/bin/claude"), version: "2.1.289")),
      hasStoredKey: false, apiKey: nil, login: .signedIn(method: "claude.ai"))
  }

  public func saveAPIKey(_ key: String) async throws {}
  public func removeAPIKey() async throws {}
  public func setClaudePath(_ path: URL?) async throws {}
  public func signInWithClaude() async throws {}
  public func signOutOfClaude() async throws {}
  public func testAgentSignIn() async throws {}
}
