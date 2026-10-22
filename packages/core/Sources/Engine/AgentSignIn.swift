import CrampetPrimitives
import Foundation

/// What the app shows of how agents authenticate (`Engine.agentSignIn()`).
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
    case missing
  }

  public struct Claude: Sendable, Hashable {
    public let executable: URL
    /// `nil` when it didn't answer `--version`.
    public let version: String?

    public init(executable: URL, version: String?) {
      self.executable = executable
      self.version = version
    }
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
  /// Why the Keychain couldn't be read (locked, or access denied), if it couldn't: a key may be
  /// saved that this doesn't see.
  public let keychainProblem: CrampetError?

  public init(
    claudePath: URL?, claude: Result<Claude, CrampetError>, hasStoredKey: Bool,
    apiKey: APIKeySource?, login: Login, keychainProblem: CrampetError? = nil
  ) {
    self.claudePath = claudePath
    self.claude = claude
    self.hasStoredKey = hasStoredKey
    self.apiKey = apiKey
    self.login = login
    self.keychainProblem = keychainProblem
  }

  public var credential: Credential {
    if let apiKey { return .apiKey(apiKey) }
    if case .signedIn = login { return .claudeLogin }
    return .missing
  }
}
