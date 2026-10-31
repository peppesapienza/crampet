import CrampetPrimitives
import Foundation

extension ClaudeCodeCLI {
  /// How Crampet runs the `claude` CLI: which executable, which config directory and how it
  /// authenticates. The same for every turn.
  public struct Configuration: Hashable, Sendable {
    public enum Authentication: Hashable, Sendable {
      /// An Anthropic API key, under `--bare`: from the agent variables or the Keychain, which come
      /// before the login (ADR-0017).
      case apiKey(String)
      /// Claude Code's standard variables for Bedrock or Vertex (`CLAUDE_CODE_USE_BEDROCK`, the
      /// cloud's region and credentials, …), under `--bare`.
      case cloudProvider([String: String])
      /// The login Claude Code keeps for the config directory: the user's own Claude subscription (or
      /// Console account), signed in through Anthropic's flow (`loginCommand`); Crampet never sees the
      /// token. Runs without `--bare`, which never reads OAuth (ADR-0012, ADR-0017).
      case claudeLogin

      var variables: [String: String] {
        switch self {
        case .apiKey(let key): ["ANTHROPIC_API_KEY": key]
        case .cloudProvider(let variables): variables
        case .claudeLogin: [:]
        }
      }

      var isBare: Bool {
        switch self {
        case .apiKey, .cloudProvider: true
        case .claudeLogin: false
        }
      }
    }

    public let executable: URL
    /// `CLAUDE_CONFIG_DIR`; `nil` runs on the user's own Claude Code setup (`~/.claude`), the default
    /// (ADR-0017). A directory of its own keeps the user's plugins, skills, settings and hooks out of
    /// the agents, and session transcripts land under it.
    public let configDirectory: URL?
    public let authentication: Authentication
    /// The agent variables a turn gets on top of the inherited ones (ADR-0017): the login shell's,
    /// the ones set in Crampet, the process's. The authentication's own come after them.
    public let variables: [String: String]
    /// How long a cancelled turn gets to end after SIGINT before it's terminated.
    public let interruptGracePeriod: Duration

    public init(
      executable: URL,
      configDirectory: URL? = nil,
      authentication: Authentication,
      variables: [String: String] = [:],
      interruptGracePeriod: Duration = .seconds(10)
    ) {
      self.executable = executable
      self.configDirectory = configDirectory
      self.authentication = authentication
      self.variables = variables
      self.interruptGracePeriod = interruptGracePeriod
    }

    /// `~/Library/Application Support/Crampet/claude`: the directory to suggest for keeping the
    /// user's own setup out (ADR-0012's default until ADR-0017).
    public static var isolatedConfigDirectory: URL {
      URL.applicationSupportDirectory.appending(
        path: "Crampet/claude", directoryHint: .isDirectory)
    }

    /// Variables `claude` may inherit from this process: the basics a CLI needs, plus proxy and
    /// certificate settings. Everything else (notably a parent Claude Code session's
    /// `ANTHROPIC_BASE_URL`, tokens and session ids) is left out.
    static let inheritedVariables: Set<String> = [
      "PATH", "HOME", "TMPDIR", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "LC_CTYPE",
      "HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "https_proxy", "http_proxy", "no_proxy",
      "SSL_CERT_FILE", "NODE_EXTRA_CA_CERTS",
    ]

    func environment(inheriting current: [String: String]) -> [String: String] {
      current.filter { Self.inheritedVariables.contains($0.key) }
        .merging(variables) { $1 }
        .merging(authentication.variables) { $1 }
        .merging(configDirectory.map { ["CLAUDE_CONFIG_DIR": $0.path] } ?? [:]) { $1 }
    }
  }
}

extension ClaudeCodeCLI.Configuration.Authentication {
  /// The authentication a run uses (ADR-0017): Bedrock or Vertex when `environment` turns one on,
  /// else its `ANTHROPIC_API_KEY`, else `storedKey` (the app's Keychain), else the Claude login.
  ///
  /// - Parameter environment: The agent variables, from wherever they came.
  public init(environment: [String: String], storedKey: String? = nil) {
    if CloudProvider(environment: environment) != nil {
      self = .cloudProvider(environment.filter { ClaudeCodeCLI.isAgentVariable($0.key) })
      return
    }
    let key = [environment["ANTHROPIC_API_KEY"], storedKey].lazy.compactMap { $0 }
      .first { !$0.isEmpty }
    self = if let key { .apiKey(key) } else { .claudeLogin }
  }

  /// The cloud a `.cloudProvider` reaches Claude through; `nil` for the other cases.
  public var cloudProvider: CloudProvider? {
    guard case .cloudProvider(let variables) = self else { return nil }
    return CloudProvider(environment: variables)
  }
}

/// A cloud Claude Code reaches Claude through, turned on by its standard variable.
public enum CloudProvider: String, Sendable, Hashable, CaseIterable {
  case bedrock
  case vertex

  /// The provider `environment` turns on: `CLAUDE_CODE_USE_BEDROCK` first, then `…_VERTEX`.
  public init?(environment: [String: String]) {
    let on = Self.allCases.first { provider in
      let value = environment[provider.variable]?.lowercased() ?? ""
      return ["1", "true", "yes"].contains(value)
    }
    guard let on else { return nil }
    self = on
  }

  /// `CLAUDE_CODE_USE_BEDROCK` or `CLAUDE_CODE_USE_VERTEX`.
  public var variable: String {
    switch self {
    case .bedrock: "CLAUDE_CODE_USE_BEDROCK"
    case .vertex: "CLAUDE_CODE_USE_VERTEX"
    }
  }

  public var title: String {
    switch self {
    case .bedrock: "Amazon Bedrock"
    case .vertex: "Google Vertex AI"
    }
  }
}

extension ClaudeCodeCLI {
  /// Whether Claude Code reads `name` to authenticate, so it's taken from the login shell and the
  /// process (ADR-0017): its own and its clouds' variables, never the whole environment, which
  /// would hand agents every exported token (and a parent session's `ANTHROPIC_BASE_URL`).
  public static func isAgentVariable(_ name: String) -> Bool {
    agentVariables.contains(name) || agentVariablePrefixes.contains { name.hasPrefix($0) }
  }

  private static let agentVariables: Set<String> = [
    "ANTHROPIC_API_KEY", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX",
    "ANTHROPIC_BEDROCK_BASE_URL", "ANTHROPIC_VERTEX_BASE_URL", "ANTHROPIC_VERTEX_PROJECT_ID",
    "CLAUDE_CODE_SKIP_BEDROCK_AUTH", "CLAUDE_CODE_SKIP_VERTEX_AUTH", "CLOUD_ML_REGION",
    "GOOGLE_APPLICATION_CREDENTIALS", "GOOGLE_CLOUD_PROJECT",
  ]

  /// Whether an agent variable holds a credential, so its value from the login shell or the process
  /// isn't shown. Vertex signs in with a credentials file, whose path isn't secret.
  public static func isSecretAgentVariable(_ name: String) -> Bool {
    secretAgentVariables.contains(name)
  }

  private static let secretAgentVariables: Set<String> = [
    "ANTHROPIC_API_KEY", "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN",
    "AWS_BEARER_TOKEN_BEDROCK",
  ]

  /// AWS's credentials, region and profile; Vertex's per-model regions.
  private static let agentVariablePrefixes = ["AWS_", "VERTEX_REGION_"]
}

extension ClaudeCodeCLI.Configuration {
  /// How a run starts `claude` on this machine: `executable` if the settings name one, else the one
  /// `findExecutable` finds, in `configDirectory`, with `variables` and the authentication they and
  /// `storedKey` give.
  ///
  /// - Parameters:
  ///   - environment: The process's, where `claude` is looked for.
  ///   - variables: The agent variables (ADR-0017).
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `executable` isn't a program or `claude` isn't
  ///   installed.
  public init(
    environment: [String: String], executable override: URL? = nil,
    configDirectory: URL? = nil, variables: [String: String] = [:], storedKey: String? = nil
  ) throws {
    let executable: URL
    if let override {
      guard FileManager.default.isExecutableFile(atPath: override.path) else {
        throw CrampetError(
          code: .agentBackendUnavailable,
          message: "\(override.path(percentEncoded: false)) isn't a program",
          hint: "Choose the `claude` executable in Crampet's settings, or clear the path")
      }
      executable = override
    } else if let found = Self.findExecutable(environment: environment) {
      executable = found
    } else {
      throw CrampetError(
        code: .agentBackendUnavailable, message: "`claude` isn't on PATH or in its usual places",
        hint: "Install Claude Code (https://code.claude.com/docs) for `crampet author` and healing")
    }
    self.init(
      executable: executable, configDirectory: configDirectory,
      authentication: Authentication(environment: variables, storedKey: storedKey),
      variables: variables)
  }

  /// Finds `claude` on `PATH`, then in the installer's usual places.
  public static func findExecutable(
    environment: [String: String] = ProcessInfo.processInfo.environment
  ) -> URL? {
    let home = URL(filePath: environment["HOME"] ?? NSHomeDirectory(), directoryHint: .isDirectory)
    let directories =
      (environment["PATH"] ?? "").split(separator: ":").map { URL(filePath: String($0)) }
      + [
        home.appending(path: ".local/bin"), home.appending(path: ".claude/local"),
        URL(filePath: "/opt/homebrew/bin"), URL(filePath: "/usr/local/bin"),
      ]
    return directories.lazy.map { $0.appending(path: "claude") }
      .first { FileManager.default.isExecutableFile(atPath: $0.path) }
  }
}

extension ClaudeCodeCLI.Configuration {
  /// `claude auth login` for the config directory. Interactive (browser sign-in), so the user
  /// runs it in a terminal; the login lands in the Keychain entry for that directory.
  public var loginCommand: String {
    (configDirectory.map { "CLAUDE_CONFIG_DIR=\($0.path.shellQuoted) " } ?? "")
      + "\(executable.path.shellQuoted) auth login"
  }
}

extension ClaudeCodeCLI.Configuration.Authentication: CustomStringConvertible,
  CustomDebugStringConvertible, CustomReflectable
{
  /// Names the kind of credential, never its value, so logs and test failures can't leak it.
  public var description: String {
    switch self {
    case .apiKey: ".apiKey(<redacted>)"
    case .cloudProvider(let variables): ".cloudProvider(\(variables.keys.sorted()), <redacted>)"
    case .claudeLogin: ".claudeLogin"
    }
  }

  public var debugDescription: String { description }
  public var customMirror: Mirror { Mirror(self, children: [:]) }
}

// `variables` can hold an API key or a cloud's secret: only their names are shown (AGENTS.md).
extension ClaudeCodeCLI.Configuration: CustomStringConvertible, CustomDebugStringConvertible,
  CustomReflectable
{
  public var description: String {
    """
    Configuration(executable: \(executable.path(percentEncoded: false)), configDirectory: \
    \(configDirectory?.path(percentEncoded: false) ?? "nil"), authentication: \(authentication), \
    variables: \(variables.keys.sorted()))
    """
  }

  public var debugDescription: String { description }

  public var customMirror: Mirror {
    Mirror(
      self,
      children: [
        "executable": executable, "configDirectory": configDirectory as Any,
        "authentication": authentication, "variables": variables.keys.sorted(),
      ])
  }
}

extension String {
  /// Quoted for a POSIX shell: in single quotes, with each `'` closed, escaped and reopened.
  fileprivate var shellQuoted: String { "'" + replacing("'", with: #"'\''"#) + "'" }
}
