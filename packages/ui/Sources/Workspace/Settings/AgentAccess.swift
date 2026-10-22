import CrampetEngine
import Foundation

/// How agents authenticate, as Settings drives it. `Engine` conforms; previews and tests pass fakes.
public protocol AgentAccess: Sendable {
  func agentSignIn(reusing previous: AgentSignIn?) async -> AgentSignIn
  func saveAPIKey(_ key: String) async throws
  func removeAPIKey() async throws
  func setClaudePath(_ path: URL?) async throws
  func signInWithClaude() async throws
  func signOutOfClaude() async throws
  func testAgentSignIn() async throws
}
