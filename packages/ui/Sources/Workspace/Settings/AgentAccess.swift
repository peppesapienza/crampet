import CrampetEngine
import Foundation

/// How agents authenticate, as Settings drives it. `Engine` conforms; previews and tests pass fakes.
public protocol AgentAccess: Sendable {
  func agentSignIn() async -> AgentSignIn
  func saveAPIKey(_ key: String) throws
  func removeAPIKey() throws
  func setClaudePath(_ path: URL?) throws
  func signInWithClaude() async throws -> AgentSignIn
  func signOutOfClaude() async throws -> AgentSignIn
  func testAgentSignIn() async throws
}
