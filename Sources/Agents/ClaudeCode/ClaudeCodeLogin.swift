import CrampetPrimitives
import CrampetProcesses
import Foundation

/// What `claude auth status` reports for Crampet's config directory.
public struct ClaudeCodeLogin: Hashable, Sendable {
  public let isLoggedIn: Bool
  /// e.g. `claude.ai`, `console`, `none`.
  public let method: String

  public init(isLoggedIn: Bool, method: String) {
    self.isLoggedIn = isLoggedIn
    self.method = method
  }

  init(statusJSON: Data) throws {
    struct Status: Decodable {
      let loggedIn: Bool
      let authMethod: String?
    }
    let status = try JSONDecoder().decode(Status.self, from: statusJSON)
    isLoggedIn = status.loggedIn
    method = status.authMethod ?? "none"
  }
}

extension ClaudeCodeBackend {
  /// Asks `claude auth status` whether Crampet's config directory has a login.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `claude` can't run or answers something else.
  public func login() async throws -> ClaudeCodeLogin {
    if let configDirectory = configuration.configDirectory {
      try FileManager.default.createDirectory(
        at: configDirectory, withIntermediateDirectories: true)
    }
    let command = ProcessCommand(
      configuration.executable, ["auth", "status", "--json"],
      environment: configuration.environment(inheriting: environment),
      inheritsEnvironment: false)
    do {
      let output = try await runner.run(command, timeout: .seconds(30), check: false)
      return try ClaudeCodeLogin(statusJSON: output.stdout)
    } catch {
      throw CrampetError(
        code: .agentBackendUnavailable, message: "Can't read `claude auth status`: \(error)",
        hint: "Install Claude Code, or check it runs")
    }
  }
}
