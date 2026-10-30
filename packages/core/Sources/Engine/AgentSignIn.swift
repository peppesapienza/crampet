import CrampetAgents
import CrampetPrimitives
import Foundation

/// What the app shows of how agents authenticate (`Engine.agentSignIn()`). No value holds a key,
/// a token or a secret variable's value.
public struct AgentSignIn: Sendable, Hashable {
  /// Where the API key agents would use comes from.
  public enum APIKeySource: Sendable, Hashable {
    /// `ANTHROPIC_API_KEY` among the agent variables.
    case environment
    case keychain
  }

  /// Who the login belongs to, for display (ADR-0017).
  public struct Account: Sendable, Hashable {
    public let email: String?
    /// `Claude Max`.
    public let plan: String?

    public init(email: String?, plan: String?) {
      self.email = email
      self.plan = plan
    }

    init(_ status: ClaudeCodeCLI.LoginStatus) {
      self.init(email: status.email, plan: status.plan?.title)
    }

    /// The email and plan that are known, in that order, for a line of text.
    public var details: [String] { [email, plan].compactMap(\.self) }
  }

  /// What `claude auth status` says about the config directory.
  public enum Login: Sendable, Hashable {
    case signedIn(Account)
    case signedOut
    /// `claude` couldn't answer (not installed, or not a `claude`).
    case unknown
  }

  /// What a run would authenticate with, in the sign-in order (ADR-0017).
  public enum Credential: Sendable, Hashable {
    /// Bedrock or Vertex, turned on by an agent variable: its title (`Amazon Bedrock`).
    case cloudProvider(String)
    case apiKey(APIKeySource)
    case claudeLogin
    /// No variables, key or login: agents can't run.
    case missing
  }

  /// An agent variable a run passes to `claude` (ADR-0017).
  public struct Variable: Sendable, Hashable, Identifiable {
    public enum Source: Sendable, Hashable {
      /// Exported by the user's login shell; read-only here.
      case loginShell
      /// Set in Settings or with `crampet auth env set`.
      case crampet
      /// This process's environment, which wins: `ANTHROPIC_API_KEY=… crampet run`.
      case process
    }

    public let name: String
    /// `nil` for a secret, whose value is never shown.
    public let value: String?
    public let isSecret: Bool
    public let source: Source

    public var id: String { name }

    /// Whether a variable named `name` holds a credential Claude Code reads, so it's kept in the
    /// Keychain however it's set.
    public static func isAlwaysSecret(_ name: String) -> Bool {
      ClaudeCodeCLI.isSecretAgentVariable(name)
    }

    /// Whether `name` is one Crampet gives `claude` itself, or one that would break the child.
    public static func isReserved(_ name: String) -> Bool {
      ["CLAUDE_CONFIG_DIR", "HOME", "PATH", "SHELL", "TMPDIR", "USER", "LOGNAME"].contains(name)
    }

    public init(name: String, value: String?, isSecret: Bool, source: Source) {
      self.name = name
      self.value = isSecret ? nil : value
      self.isSecret = isSecret
      self.source = source
    }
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
  /// The chosen `CLAUDE_CONFIG_DIR`; `nil` is the user's own `~/.claude` (ADR-0017).
  public let configDirectory: URL?
  /// Whether the Keychain holds a key, used or not.
  public let hasStoredKey: Bool
  /// The key a run would use, if it uses one.
  public let apiKey: APIKeySource?
  /// Bedrock or Vertex, when an agent variable turns one on: its title.
  public let cloudProvider: String?
  /// The agent variable that signs in (`ANTHROPIC_API_KEY`, `CLAUDE_CODE_USE_BEDROCK`), if one does.
  public let signingVariable: String?
  public let login: Login
  /// By name; each once, from the source that wins.
  public let variables: [Variable]
  /// Why the Keychain's API key couldn't be read (locked, or access denied), if it couldn't: a key
  /// may be saved that this doesn't see. Secret variables are read only by a run.
  public let keychainProblem: CrampetError?

  public init(
    claudePath: URL?, claude: Result<Claude, CrampetError>, configDirectory: URL? = nil,
    hasStoredKey: Bool, apiKey: APIKeySource?, cloudProvider: String? = nil,
    signingVariable: String? = nil, login: Login, variables: [Variable] = [],
    keychainProblem: CrampetError? = nil
  ) {
    self.claudePath = claudePath
    self.claude = claude
    self.configDirectory = configDirectory
    self.hasStoredKey = hasStoredKey
    self.apiKey = apiKey
    self.cloudProvider = cloudProvider
    self.signingVariable = signingVariable
    self.login = login
    self.variables = variables
    self.keychainProblem = keychainProblem
  }

  public var credential: Credential {
    if let cloudProvider { return .cloudProvider(cloudProvider) }
    if let apiKey { return .apiKey(apiKey) }
    if case .signedIn = login { return .claudeLogin }
    return .missing
  }

  /// `~/.claude` when it's the user's own directory, else the chosen one's path.
  public var configDirectoryName: String { configDirectory.claudeConfigDirectoryName }
}

extension URL? {
  /// `~/.claude` for `nil`, the user's own directory, else the path.
  var claudeConfigDirectoryName: String { self?.path(percentEncoded: false) ?? "~/.claude" }
}
