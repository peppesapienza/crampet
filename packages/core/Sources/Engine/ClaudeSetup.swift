import CrampetAgents
import CrampetPrimitives
import Foundation

/// Where `claude` is and how it authenticates, from the settings, the Keychain, the login shell and
/// the environment; shared by Engine's use cases and `doctor` (ADR-0017).
struct ClaudeSetup: Sendable {
  let environment: [String: String]
  let settings: URL
  let apiKeys: any APIKeyStore
  let secrets: any AgentSecretStore
  let loginShell: any LoginShellReading

  /// An agent variable as the sources give it: a secret set in Crampet has no value until a run
  /// reads it from the Keychain.
  struct ResolvedVariable: Sendable, Hashable {
    let name: String
    let value: String?
    let isSecret: Bool
    let source: AgentSignIn.Variable.Source

    var shown: AgentSignIn.Variable {
      .init(name: name, value: value, isSecret: isSecret, source: source)
    }
  }

  /// The agent variables in `machine`, the login shell and the process, each from the source that
  /// wins: the process, then the ones set in Crampet, then the login shell. Reads no secret from
  /// the Keychain, so listing them never prompts.
  func variables(_ machine: MachineSettings, refreshingShell: Bool = false) async
    -> [ResolvedVariable]
  {
    let shell = await loginShell.agentVariables(refresh: refreshingShell)
    let set = (machine.agentVariables ?? []).map { variable in
      // An older entry may hold a credential in plain text; it's still shown as a secret.
      ResolvedVariable(
        name: variable.name, value: variable.secret ? nil : variable.value,
        isSecret: variable.secret || ClaudeCodeCLI.isSecretAgentVariable(variable.name),
        source: .crampet)
    }
    let process = environment.filter { ClaudeCodeCLI.isAgentVariable($0.key) }
    func listed(_ variables: [String: String], _ source: AgentSignIn.Variable.Source)
      -> [ResolvedVariable]
    {
      variables.map {
        .init(
          name: $0.key, value: $0.value, isSecret: ClaudeCodeCLI.isSecretAgentVariable($0.key),
          source: source)
      }
    }
    let resolved = Dictionary(
      (listed(shell, .loginShell) + set + listed(process, .process)).map { ($0.name, $0) }
    ) { $1 }
    // Crampet's in the order they were added, then the others by name.
    let added = set.map(\.name)
    let others = Set(resolved.keys).subtracting(added).sorted()
    return (added + others).compactMap { resolved[$0] }
  }

  /// The variables as a run passes them, with the secrets set in Crampet read from the Keychain.
  ///
  /// - Throws: `STORAGE_FAILED` when the Keychain won't give one: a run without it would fail
  ///   further on, or sign in some other way than the user set up.
  func environment(_ variables: [ResolvedVariable]) throws -> [String: String] {
    var environment: [String: String] = [:]
    for variable in variables {
      environment[variable.name] =
        if let value = variable.value {
          value
        } else {
          try secret(variable.name)
        }
    }
    return environment
  }

  private func secret(_ name: String) throws -> String {
    let value: String?
    do {
      value = try secrets.value(of: name)
    } catch {
      throw CrampetError(
        code: .storageFailed, message: "Can't read \(name) from the Keychain: \(error)",
        hint: "Unlock the Keychain and allow Crampet, or set \(name) again")
    }
    guard let value else {
      throw CrampetError(
        code: .storageFailed, message: "\(name) is missing from the Keychain",
        hint: "Set \(name) again, or remove it")
    }
    return value
  }

  /// How a run starts `claude`: the settings' path or the one found, in the chosen config
  /// directory, with the agent variables and the authentication they give, else the Keychain's
  /// key, else the Claude login. The Keychain's key is read only when the variables have neither,
  /// so a CI run never asks for it. A key that can't be read counts as having none (a denied prompt
  /// shouldn't stop a Claude login from working); Settings says why.
  ///
  /// - Throws: `STORAGE_FAILED` when a secret variable can't be read.
  func configuration() async throws -> ClaudeCodeCLI.Configuration {
    let machine = try MachineSettings(at: settings)
    let variables = try environment(await self.variables(machine))
    let usesVariables =
      ClaudeCodeCLI.Configuration.Authentication(environment: variables) != .claudeLogin
    return try ClaudeCodeCLI.Configuration(
      environment: environment, executable: machine.claudeExecutable,
      configDirectory: machine.configDirectory, variables: variables,
      storedKey: usesVariables ? nil : (try? apiKeys.key()) ?? nil)
  }

  func cli() async throws -> ClaudeCodeCLI {
    ClaudeCodeCLI(configuration: try await configuration(), environment: environment)
  }

  /// `claude` always on the Claude login, with no agent variables: for signing in and out and the
  /// login's status, which a key doesn't change.
  func loginCLI() throws -> ClaudeCodeCLI {
    try loginCLI(MachineSettings(at: settings))
  }

  private func loginCLI(_ machine: MachineSettings) throws -> ClaudeCodeCLI {
    let executable = try ClaudeCodeCLI.Configuration(
      environment: environment, executable: machine.claudeExecutable
    ).executable
    return ClaudeCodeCLI(
      configuration: .init(
        executable: executable, configDirectory: machine.configDirectory,
        authentication: .claudeLogin),
      environment: environment)
  }

  func state(reusing previous: AgentSignIn? = nil, refreshingShell: Bool = false) async
    -> AgentSignIn
  {
    typealias Authentication = ClaudeCodeCLI.Configuration.Authentication
    let machine = Result { try MachineSettings(at: settings) }
    let current = (try? machine.get()) ?? MachineSettings()
    // `claude` needs only the settings, so it runs while the login shell is read.
    async let found = claude(reusing: previous, machine)

    let resolved =
      if case .success = machine {
        await variables(current, refreshingShell: refreshingShell)
      } else {
        [ResolvedVariable]()
      }
    // Which credential signs in needs only whether a secret is set, not its value.
    let authentication = Authentication(
      environment: Dictionary(uniqueKeysWithValues: resolved.map { ($0.name, $0.value ?? "set") }))

    var keychainProblem: CrampetError?
    let stored: String?
    do {
      stored = try apiKeys.key()
    } catch {
      (stored, keychainProblem) = (nil, CrampetError(wrapping: error, code: .storageFailed))
    }
    let apiKey: AgentSignIn.APIKeySource? =
      switch authentication {
      case .apiKey: .environment
      case .cloudProvider: nil
      case .claudeLogin: stored?.isEmpty == false ? .keychain : nil
      }

    let signingVariable: String? =
      switch authentication {
      case .apiKey: "ANTHROPIC_API_KEY"
      case .cloudProvider: authentication.cloudProvider?.variable
      case .claudeLogin: nil
      }
    let (claude, login) = await found
    return AgentSignIn(
      claudePath: current.claudeExecutable, claude: claude,
      configDirectory: current.configDirectory, hasStoredKey: stored?.isEmpty == false,
      apiKey: apiKey, cloudProvider: authentication.cloudProvider?.title,
      signingVariable: signingVariable, login: login, variables: resolved.map(\.shown),
      keychainProblem: keychainProblem)
  }

  /// What `previous` found of `claude` and its login, when the settings it was found with haven't
  /// changed; else what `probe` finds.
  private func claude(
    reusing previous: AgentSignIn?, _ machine: Result<MachineSettings, any Error>
  ) async -> (Result<AgentSignIn.Claude, CrampetError>, AgentSignIn.Login) {
    if let previous, case .success(let current) = machine,
      previous.claudePath == current.claudeExecutable,
      previous.configDirectory == current.configDirectory
    {
      return (previous.claude, previous.login)
    }
    return await probe(machine)
  }

  /// Runs `claude --version` and `claude auth status` together.
  private func probe(
    _ machine: Result<MachineSettings, any Error>
  ) async -> (Result<AgentSignIn.Claude, CrampetError>, AgentSignIn.Login) {
    do {
      let cli = try loginCLI(machine.get())
      async let version = try? cli.version()
      async let status = try? cli.loginStatus()
      let claude = AgentSignIn.Claude(
        executable: cli.configuration.executable, version: await version)
      let login: AgentSignIn.Login =
        if let status = await status {
          status.isLoggedIn ? .signedIn(.init(status)) : .signedOut
        } else {
          .unknown
        }
      return (.success(claude), login)
    } catch {
      return (.failure(CrampetError(wrapping: error, code: .agentBackendUnavailable)), .unknown)
    }
  }
}

extension MachineSettings {
  /// The `claude` the settings name.
  var claudeExecutable: URL? { claudePath.map { URL(filePath: $0) } }

  var configDirectory: URL? {
    claudeConfigDirectory.map { URL(filePath: $0, directoryHint: .isDirectory) }
  }
}
