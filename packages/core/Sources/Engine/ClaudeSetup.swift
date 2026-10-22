import CrampetAgents
import CrampetPrimitives
import Foundation

/// Where `claude` is and how it authenticates, from the settings, the Keychain and the
/// environment; shared by Engine's use cases and `doctor`.
struct ClaudeSetup: Sendable {
  let environment: [String: String]
  let settings: URL
  let apiKeys: any APIKeyStore

  /// How a run starts `claude`: the settings' path or the one found, with the environment's API key,
  /// else the Keychain's, else the Claude login. The Keychain is read only when the environment has
  /// no key, so a CI run never asks for it.
  func configuration() throws -> ClaudeCodeCLI.Configuration {
    let hasEnvironmentKey =
      ClaudeCodeCLI.Configuration.Authentication(environment: environment)
      != .claudeLogin
    return try ClaudeCodeCLI.Configuration(
      environment: environment, executable: try claudePath(),
      storedKey: hasEnvironmentKey ? nil : try apiKeys.key())
  }

  func cli() throws -> ClaudeCodeCLI {
    ClaudeCodeCLI(configuration: try configuration(), environment: environment)
  }

  /// `claude` always on the Claude login: for signing in and out, which an API key doesn't change.
  func loginCLI() throws -> ClaudeCodeCLI {
    try loginCLI(path: claudePath())
  }

  private func loginCLI(path: URL?) throws -> ClaudeCodeCLI {
    let executable = try ClaudeCodeCLI.Configuration(
      environment: environment, executable: path
    ).executable
    return ClaudeCodeCLI(
      configuration: .init(executable: executable, authentication: .claudeLogin),
      environment: environment)
  }

  func state() async -> AgentSignIn {
    typealias Authentication = ClaudeCodeCLI.Configuration.Authentication
    let path = Result { try claudePath() }
    let stored = ((try? apiKeys.key()) ?? nil)
    let apiKey: AgentSignIn.APIKeySource? =
      if Authentication(environment: environment) != .claudeLogin {
        .environment
      } else if Authentication(environment: [:], storedKey: stored) != .claudeLogin {
        .keychain
      } else {
        nil
      }

    let claude: Result<AgentSignIn.Claude, CrampetError>
    var login = AgentSignIn.Login.unknown
    do {
      let cli = try loginCLI(path: path.get())
      async let version = try? cli.version()
      async let status = try? cli.loginStatus()
      claude = .success(.init(executable: cli.configuration.executable, version: await version))
      if let status = await status {
        login = status.isLoggedIn ? .signedIn(method: status.method?.rawValue) : .signedOut
      }
    } catch {
      claude = .failure(
        error as? CrampetError
          ?? CrampetError(code: .agentBackendUnavailable, message: "\(error)"))
    }
    return AgentSignIn(
      claudePath: (try? path.get()) ?? nil, claude: claude, hasStoredKey: stored?.isEmpty == false,
      apiKey: apiKey, login: login)
  }

  /// The `claude` the settings name.
  ///
  /// - Throws: `STORAGE_FAILED` when the settings can't be read.
  private func claudePath() throws -> URL? {
    try MachineSettings(at: settings).claudePath.map { URL(filePath: $0) }
  }
}
