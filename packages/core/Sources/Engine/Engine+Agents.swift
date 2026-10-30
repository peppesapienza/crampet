import CrampetAgents
import CrampetPrimitives
import CrampetProjects
import Foundation

// How agents authenticate, for the app's Settings, `crampet auth` and `doctor` (ADR-0012,
// ADR-0017). The key, the secrets, the `claude` path and the config directory are stored here; the
// Claude login is Claude Code's, which this only starts and reads the status of. No value Engine
// returns holds the key, the token or a secret.

extension Engine {
  /// Where the `claude` CLI is and how it would authenticate, as `doctor` and a run would find it.
  /// Reads the settings, the Keychain and the login shell, and runs `claude --version` and `claude
  /// auth status` (two child processes, together), so it costs no model request.
  ///
  /// - Parameters:
  ///   - previous: An earlier answer. When `claude` and its config directory are still the same,
  ///     its version and login are taken from it and no process runs: right after the key changed.
  ///   - refreshingShell: Reads the login shell again, for "Check again" after editing `~/.zshrc`.
  @concurrent
  public nonisolated func agentSignIn(
    reusing previous: AgentSignIn? = nil, refreshingShell: Bool = false
  ) async -> AgentSignIn {
    await claudeSetup.state(reusing: previous, refreshingShell: refreshingShell)
  }

  /// The agent variables a run would pass, without running `claude` or reading the API key.
  ///
  /// - Throws: `STORAGE_FAILED` when the settings can't be read.
  @concurrent
  public nonisolated func agentVariables() async throws -> [AgentSignIn.Variable] {
    let setup = claudeSetup
    return await setup.variables(try MachineSettings(at: setup.settings)).map(\.shown)
  }

  /// Keeps `key` in the Keychain for agents to authenticate with, unless an agent variable gives
  /// `ANTHROPIC_API_KEY` or a cloud, which come first.
  ///
  /// - Throws: `INVALID_ARGS` for an empty key; `STORAGE_FAILED` when the Keychain refuses.
  @concurrent
  public nonisolated func saveAPIKey(_ key: String) async throws {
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
  @concurrent
  public nonisolated func removeAPIKey() async throws {
    try adapters.apiKeys.remove()
  }

  /// Makes agents run `path` instead of the `claude` found on `PATH`; `nil` goes back to finding it.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `path` isn't a program; `STORAGE_FAILED` when the
  ///   settings can't be written.
  @concurrent
  public nonisolated func setClaudePath(_ path: URL?) async throws {
    if let path { _ = try ClaudeCodeCLI.Configuration(environment: environment, executable: path) }
    try MachineSettings.update(at: configuration.settings) { $0.claudePath = path?.path }
  }

  /// Makes agents run with `directory` as `CLAUDE_CONFIG_DIR`, which has a login of its own; `nil`
  /// goes back to the user's own `~/.claude` (ADR-0017). Neither login is signed out.
  ///
  /// - Throws: `INVALID_ARGS` when `directory` is a file; `STORAGE_FAILED` when the settings
  ///   can't be written.
  @concurrent
  public nonisolated func setClaudeConfigDirectory(_ directory: URL?) async throws {
    if let directory {
      var isDirectory: ObjCBool = false
      if FileManager.default.fileExists(atPath: directory.path, isDirectory: &isDirectory),
        !isDirectory.boolValue
      {
        throw CrampetError(
          code: .invalidArguments,
          message: "\(directory.path(percentEncoded: false)) is a file, not a directory",
          hint: "Choose a folder; Claude Code creates what it needs in it")
      }
    }
    // Choosing `~/.claude` itself is the default: with `CLAUDE_CONFIG_DIR` set, even to it, Claude
    // Code keeps the login under another Keychain item and reads as signed out.
    let own = URL.homeDirectory.appending(path: ".claude", directoryHint: .isDirectory)
    let chosen = directory.flatMap { $0.isSameDirectory(as: own) ? nil : $0.standardizedFileURL }
    try MachineSettings.update(at: configuration.settings) {
      $0.claudeConfigDirectory = chosen?.path
    }
  }

  /// The directory to suggest for keeping the user's own Claude Code setup out of the agents.
  public nonisolated var isolatedClaudeConfigDirectory: URL {
    ClaudeCodeCLI.Configuration.isolatedConfigDirectory
  }

  /// Sets an agent variable, replacing one of the same name (ADR-0017). A secret's value goes to
  /// the Keychain and is never shown or logged; anything else is kept in the settings. A
  /// credential Claude Code reads (`ANTHROPIC_API_KEY`) is always a secret.
  ///
  /// - Throws: `INVALID_ARGS` for a name that isn't a variable's or an empty value;
  ///   `STORAGE_FAILED` when the Keychain or the settings refuse.
  @concurrent
  public nonisolated func setAgentVariable(name: String, value: String, isSecret: Bool)
    async throws
  {
    let name = name.trimmingCharacters(in: .whitespaces)
    guard name.isVariableName else {
      throw CrampetError(
        code: .invalidArguments, message: "`\(name)` isn't a variable name",
        hint: "Use letters, digits and underscores, not starting with a digit: AWS_REGION")
    }
    if AgentSignIn.Variable.isReserved(name) {
      throw CrampetError(
        code: .invalidArguments, message: "Agents can't be given their own \(name)",
        hint: name == "CLAUDE_CONFIG_DIR"
          ? "Choose the login directory instead: crampet auth config-dir <dir>"
          : "Crampet passes \(name) to agents itself")
    }
    guard !value.isEmpty else {
      throw CrampetError(
        code: .invalidArguments, message: "\(name) has no value",
        hint: "Give it one, or remove the variable")
    }
    let isSecret = isSecret || AgentSignIn.Variable.isAlwaysSecret(name)
    if isSecret {
      try adapters.agentSecrets.save(value, as: name)
    } else {
      try adapters.agentSecrets.remove(name)
    }
    try MachineSettings.update(at: configuration.settings) { settings in
      var variables = settings.agentVariables ?? []
      let variable = MachineSettings.AgentVariable(
        name: name, value: isSecret ? nil : value, secret: isSecret)
      if let index = variables.firstIndex(where: { $0.name == name }) {
        variables[index] = variable
      } else {
        variables.append(variable)
      }
      settings.agentVariables = variables
    }
  }

  /// Removes an agent variable set in Crampet; one it doesn't have is fine. A variable of the
  /// same name from the login shell or the process is then used, if there's one.
  ///
  /// - Throws: `STORAGE_FAILED` when the Keychain or the settings refuse.
  @concurrent
  public nonisolated func removeAgentVariable(named name: String) async throws {
    try adapters.agentSecrets.remove(name)
    try MachineSettings.update(at: configuration.settings) { settings in
      settings.agentVariables?.removeAll { $0.name == name }
    }
  }

  /// Signs in to Claude Code with the user's Claude account, in the chosen config directory: Claude
  /// Code opens the browser and this returns once the user has finished there. Cancelling the
  /// calling task stops it.
  ///
  /// - Throws: `TIMEOUT` when it isn't finished in 10 minutes; `AGENT_BACKEND_UNAVAILABLE` when
  ///   `claude` can't run or the sign-in fails.
  @concurrent
  public nonisolated func signInWithClaude() async throws {
    _ = try await claudeSetup.loginCLI().signIn()
  }

  /// Signs out of the login in the chosen config directory: with `~/.claude`, that's the user's
  /// own `claude` login too.
  @concurrent
  public nonisolated func signOutOfClaude() async throws {
    try await claudeSetup.loginCLI().signOut()
  }

  /// `claude auth login` for the chosen config directory, to run in a terminal.
  @concurrent
  public nonisolated func claudeLoginCommand() async throws -> String {
    try claudeSetup.loginCLI().configuration.loginCommand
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
      environment: environment, settings: configuration.settings, apiKeys: adapters.apiKeys,
      secrets: adapters.agentSecrets, loginShell: adapters.loginShell)
  }
}

extension URL {
  fileprivate func isSameDirectory(as other: URL) -> Bool {
    func resolved(_ url: URL) -> String {
      url.standardizedFileURL.resolvingSymlinksInPath().path(percentEncoded: false)
        .trimmingSuffix("/")
    }
    return resolved(self) == resolved(other)
  }
}

extension String {
  fileprivate func trimmingSuffix(_ suffix: String) -> String {
    hasSuffix(suffix) ? String(dropLast(suffix.count)) : self
  }
}
