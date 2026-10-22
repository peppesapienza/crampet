import CrampetAgents
import CrampetPrimitives
import Foundation

// How agents authenticate, for the app's Settings and `doctor` (ADR-0012). The key and the
// `claude` path are stored here; the Claude login is Claude Code's, which this only starts and
// reads the status of. Neither the key nor the token appears in any value Engine returns.

extension Engine {
  /// Where the `claude` CLI is and how it would authenticate, as `doctor` and a run would find it.
  /// Reads the Keychain and runs `claude` for its version and `auth status`, so it costs no model
  /// request.
  @concurrent
  public nonisolated func agentSignIn() async -> AgentSignIn {
    await claudeSetup.state()
  }

  /// Keeps `key` in the Keychain for agents to authenticate with, unless `ANTHROPIC_API_KEY` is
  /// set, which comes first.
  ///
  /// - Throws: `INVALID_ARGS` for an empty key; `STORAGE_FAILED` when the Keychain refuses.
  public nonisolated func saveAPIKey(_ key: String) throws {
    let key = key.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !key.isEmpty else {
      throw CrampetError(
        code: .invalidArguments, message: "The API key is empty",
        hint: "Paste a key from console.anthropic.com")
    }
    try adapters.apiKeys.save(key)
  }

  /// Forgets the key in the Keychain; agents then use the Claude login.
  ///
  /// - Throws: `STORAGE_FAILED` when the Keychain refuses.
  public nonisolated func removeAPIKey() throws {
    try adapters.apiKeys.remove()
  }

  /// Makes agents run `path` instead of the `claude` found on `PATH`; `nil` goes back to finding it.
  ///
  /// - Throws: `INVALID_ARGS` when `path` isn't a program; `STORAGE_FAILED` when the settings can't
  ///   be written.
  public nonisolated func setClaudePath(_ path: URL?) throws {
    if let path, !FileManager.default.isExecutableFile(atPath: path.path) {
      throw CrampetError(
        code: .invalidArguments, message: "\(path.path(percentEncoded: false)) isn't a program",
        hint: "Choose the `claude` executable, usually ~/.local/bin/claude")
    }
    var settings = try MachineSettings(at: configuration.settings)
    settings.claudePath = path?.path
    try settings.write(to: configuration.settings)
  }

  /// Signs in to Claude Code with the user's Claude account, in Crampet's config directory: Claude
  /// Code opens the browser and this returns once the user has finished there. Cancelling the
  /// calling task stops it.
  ///
  /// - Throws: `TIMEOUT` when it isn't finished in 10 minutes; `AGENT_BACKEND_UNAVAILABLE` when
  ///   `claude` can't run or the sign-in fails.
  @concurrent
  public nonisolated func signInWithClaude() async throws -> AgentSignIn {
    _ = try await claudeSetup.loginCLI().signIn()
    return await claudeSetup.state()
  }

  /// Signs out of the login in Crampet's config directory (not the user's own `claude` login).
  @concurrent
  public nonisolated func signOutOfClaude() async throws -> AgentSignIn {
    try await claudeSetup.loginCLI().signOut()
    return await claudeSetup.state()
  }

  /// Sends one minimal request with the authentication a run would use, because a login that
  /// `auth status` reports can still have expired (ADR-0012). Costs a fraction of a cent.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` with what to do (sign in, check the key); `TIMEOUT`.
  @concurrent
  public nonisolated func testAgentSignIn() async throws {
    _ = try await claudeSetup.cli().checkAuthentication()
  }

  nonisolated var claudeSetup: ClaudeSetup {
    ClaudeSetup(
      environment: environment, settings: configuration.settings, apiKeys: adapters.apiKeys)
  }
}

/// What the app shows of how agents authenticate.
public struct AgentSignIn: Sendable, Hashable {
  /// Where the API key agents would use comes from. The environment's comes first.
  public enum APIKeySource: Sendable, Hashable {
    case environment
    case keychain
  }

  /// What `claude auth status` says about Crampet's config directory.
  public enum Login: Sendable, Hashable {
    case signedIn(method: String?)
    case signedOut
    /// `claude` couldn't answer (not installed, or not a `claude`).
    case unknown
  }

  /// What a run would authenticate with.
  public enum Credential: Sendable, Hashable {
    case apiKey(APIKeySource)
    case claudeLogin
    /// No key and no login: agents can't run.
    case none
  }

  /// The program the settings name instead of the one on `PATH`, if any.
  public let claudePath: URL?
  /// The `claude` agents run, or why there's none.
  public let claude: Result<Claude, CrampetError>
  /// Whether the Keychain holds a key, used or not.
  public let hasStoredKey: Bool
  /// The key a run would use.
  public let apiKey: APIKeySource?
  public let login: Login

  public struct Claude: Sendable, Hashable {
    public let executable: URL
    /// `nil` when it didn't answer `--version`.
    public let version: String?

    public init(executable: URL, version: String?) {
      self.executable = executable
      self.version = version
    }
  }

  public init(
    claudePath: URL?, claude: Result<Claude, CrampetError>, hasStoredKey: Bool,
    apiKey: APIKeySource?, login: Login
  ) {
    self.claudePath = claudePath
    self.claude = claude
    self.hasStoredKey = hasStoredKey
    self.apiKey = apiKey
    self.login = login
  }

  public var credential: Credential {
    if let apiKey { return .apiKey(apiKey) }
    if case .signedIn = login { return .claudeLogin }
    return .none
  }
}

/// Where `claude` is and how it authenticates, from the settings, the Keychain and the
/// environment; shared by Engine's use cases and `doctor`.
struct ClaudeSetup: Sendable {
  let environment: [String: String]
  let settings: URL
  let apiKeys: any APIKeyStore

  /// How a run starts `claude`: the settings' path or the one found, with the environment's API key,
  /// else the Keychain's, else the Claude login.
  func configuration() throws -> ClaudeCodeCLI.Configuration {
    try ClaudeCodeCLI.Configuration(
      environment: environment, executable: try claudePath(), storedKey: try apiKeys.key())
  }

  func cli() throws -> ClaudeCodeCLI {
    ClaudeCodeCLI(configuration: try configuration(), environment: environment)
  }

  /// `claude` always on the Claude login: for signing in and out, which an API key doesn't change.
  func loginCLI() throws -> ClaudeCodeCLI {
    let executable = try ClaudeCodeCLI.Configuration(
      environment: environment, executable: try claudePath()
    ).executable
    return ClaudeCodeCLI(
      configuration: .init(executable: executable, authentication: .claudeLogin),
      environment: environment)
  }

  func state() async -> AgentSignIn {
    let claudePath = try? claudePath()
    let environmentKey = environment["ANTHROPIC_API_KEY"].map { !$0.isEmpty } ?? false
    let storedKey = ((try? apiKeys.key()) ?? nil).map { !$0.isEmpty } ?? false
    let apiKey: AgentSignIn.APIKeySource? =
      if environmentKey { .environment } else if storedKey { .keychain } else { nil }

    let claude: Result<AgentSignIn.Claude, CrampetError>
    var login = AgentSignIn.Login.unknown
    do {
      let cli = try loginCLI()
      let version = try? await cli.version()
      claude = .success(.init(executable: cli.configuration.executable, version: version))
      if version != nil, let status = try? await cli.loginStatus() {
        login = status.isLoggedIn ? .signedIn(method: status.method?.rawValue) : .signedOut
      }
    } catch {
      claude = .failure(
        error as? CrampetError
          ?? CrampetError(code: .agentBackendUnavailable, message: "\(error)"))
    }
    return AgentSignIn(
      claudePath: claudePath, claude: claude, hasStoredKey: storedKey, apiKey: apiKey,
      login: login)
  }

  /// The `claude` the settings name.
  ///
  /// - Throws: `STORAGE_FAILED` when the settings can't be read.
  private func claudePath() throws -> URL? {
    try MachineSettings(at: settings).claudePath.map { URL(filePath: $0) }
  }
}
