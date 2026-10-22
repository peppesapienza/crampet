import CrampetPrimitives
import Foundation

extension ClaudeCodeCLI {
  /// How Crampet runs the `claude` CLI: which executable, which config directory and how it
  /// authenticates. The same for every turn.
  public struct Configuration: Hashable, Sendable {
    public enum Authentication: Hashable, Sendable {
      /// An Anthropic API key, under `--bare`. What Crampet ships with (ADR-0007).
      case apiKey(String)
      /// Claude Code's standard variables for Bedrock or Vertex (`CLAUDE_CODE_USE_BEDROCK`, the
      /// cloud's region and credentials, …), under `--bare`.
      case cloudProvider([String: String])
      /// The login Claude Code keeps for Crampet's config directory: the user's own Claude subscription
      /// (or Console account), signed in once through Anthropic's flow (`loginCommand`); Crampet never
      /// sees the token. Runs without `--bare`, which never reads OAuth; Crampet's config directory,
      /// `--strict-mcp-config` and `--tools ""` keep the user's own setup out.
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
    /// `CLAUDE_CONFIG_DIR`, owned by Crampet: agents never see the user's own plugins, skills, settings
    /// or MCP servers, and session transcripts land under it. `nil` runs on the user's own Claude Code
    /// setup (`~/.claude`): for experiments only, since agents then behave differently per machine
    /// (ADR-0012).
    public let configDirectory: URL?
    public let authentication: Authentication
    /// How long a cancelled turn gets to end after SIGINT before it's terminated.
    public let interruptGracePeriod: Duration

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

    func environment(inheriting current: [String: String]) -> [String: String] {
      current.filter { Self.inheritedVariables.contains($0.key) }
        .merging(authentication.variables) { $1 }
        .merging(configDirectory.map { ["CLAUDE_CONFIG_DIR": $0.path] } ?? [:]) { $1 }
    }
  }
}

extension ClaudeCodeCLI.Configuration.Authentication {
  /// The authentication a run uses (ADR-0012): an API key in `ANTHROPIC_API_KEY` if there's one,
  /// else `storedKey` (the app's Keychain), else the Claude login in Crampet's config directory.
  public init(environment: [String: String], storedKey: String? = nil) {
    let key = [environment["ANTHROPIC_API_KEY"], storedKey].lazy.compactMap { $0 }
      .first { !$0.isEmpty }
    self = if let key { .apiKey(key) } else { .claudeLogin }
  }
}

extension ClaudeCodeCLI.Configuration {
  /// How a run starts `claude` on this machine: `executable` if the settings name one, else the one
  /// `findExecutable` finds, in Crampet's config directory, with the authentication `environment`
  /// and `storedKey` give.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `executable` isn't a program or `claude` isn't
  ///   installed.
  public init(
    environment: [String: String], executable override: URL? = nil, storedKey: String? = nil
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
      executable: executable,
      authentication: Authentication(environment: environment, storedKey: storedKey))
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

extension String {
  /// Quoted for a POSIX shell: in single quotes, with each `'` closed, escaped and reopened.
  fileprivate var shellQuoted: String { "'" + replacing("'", with: #"'\''"#) + "'" }
}
