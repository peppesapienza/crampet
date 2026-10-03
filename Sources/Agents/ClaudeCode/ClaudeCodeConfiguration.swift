import Foundation

/// How Crampet runs the `claude` CLI: which executable, which config directory and which
/// credentials. The same for every turn.
public struct ClaudeCodeConfiguration: Hashable, Sendable {
  /// The `claude` executable.
  public var executable: URL
  /// `CLAUDE_CONFIG_DIR`, owned by Crampet: agents never see the user's own plugins, skills,
  /// settings or MCP servers, and session transcripts land under it (`projects/<cwd>/<id>.jsonl`).
  public var configDirectory: URL
  /// Credentials and provider settings, e.g. `ANTHROPIC_API_KEY`, or the Bedrock/Vertex variables.
  public var credentials: [String: String]
  /// How long a cancelled turn gets to end after SIGINT before it's terminated.
  public var interruptGracePeriod: Duration

  public init(
    executable: URL,
    configDirectory: URL = Self.defaultConfigDirectory,
    credentials: [String: String],
    interruptGracePeriod: Duration = .seconds(10)
  ) {
    self.executable = executable
    self.configDirectory = configDirectory
    self.credentials = credentials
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
      .merging(credentials) { $1 }
      .merging(["CLAUDE_CONFIG_DIR": configDirectory.path]) { $1 }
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
