import Foundation

/// How Crampet runs the `claude` CLI: which executable, which config directory and how it
/// authenticates. The same for every turn.
public struct ClaudeCodeConfiguration: Hashable, Sendable {
  public enum Authentication: Hashable, Sendable {
    /// An Anthropic API key, or the Bedrock/Vertex variables, under `--bare`. What Crampet ships
    /// with (ADR-0007).
    case api([String: String])
    /// The login Claude Code keeps for Crampet's config directory: the user's own Claude
    /// subscription (or Console account), signed in once through Anthropic's own flow
    /// (`loginCommand`). Crampet never sees or stores the token. Runs without `--bare`, which
    /// never reads OAuth; Crampet's config directory, `--strict-mcp-config` and `--tools ""` keep
    /// the user's own setup out.
    case claudeLogin

    public static func apiKey(_ key: String) -> Authentication {
      .api(["ANTHROPIC_API_KEY": key])
    }

    var variables: [String: String] {
      switch self {
      case .api(let variables): variables
      case .claudeLogin: [:]
      }
    }

    /// Whether turns run with `--bare`.
    var isBare: Bool {
      if case .api = self { true } else { false }
    }
  }

  /// The `claude` executable.
  public var executable: URL
  /// `CLAUDE_CONFIG_DIR`, owned by Crampet: agents never see the user's own plugins, skills,
  /// settings or MCP servers, and session transcripts land under it (`projects/<cwd>/<id>.jsonl`).
  /// `nil` runs on the user's own Claude Code setup (`~/.claude`, its login, plugins, hooks and
  /// CLAUDE.md): for experiments only, since agents then behave differently per machine
  /// (ADR-0012).
  public var configDirectory: URL?
  public var authentication: Authentication
  /// How long a cancelled turn gets to end after SIGINT before it's terminated.
  public var interruptGracePeriod: Duration

  public init(
    executable: URL,
    configDirectory: URL? = Self.defaultConfigDirectory,
    authentication: Authentication,
    interruptGracePeriod: Duration = .seconds(10)
  ) {
    self.executable = executable
    self.configDirectory = configDirectory
    self.authentication = authentication
    self.interruptGracePeriod = interruptGracePeriod
  }

  /// `~/Library/Application Support/Crampet/claude`.
  public static var defaultConfigDirectory: URL {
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

  /// The whole environment for `claude`.
  func environment(inheriting current: [String: String]) -> [String: String] {
    current.filter { Self.inheritedVariables.contains($0.key) }
      .merging(authentication.variables) { $1 }
      .merging(configDirectory.map { ["CLAUDE_CONFIG_DIR": $0.path] } ?? [:]) { $1 }
  }
}

extension ClaudeCodeConfiguration {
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

extension ClaudeCodeConfiguration {
  /// `claude auth login` for the config directory. Interactive (browser sign-in), so the user
  /// runs it in a terminal; the login lands in the Keychain entry for that directory.
  public var loginCommand: String {
    (configDirectory.map { "CLAUDE_CONFIG_DIR='\($0.path)' " } ?? "")
      + "'\(executable.path)' auth login"
  }
}
