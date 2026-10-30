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

  /// An agent variable with its value, as a run passes it.
  struct ResolvedVariable: Sendable, Hashable {
    let name: String
    let value: String
    let isSecret: Bool
    let source: AgentSignIn.Variable.Source
  }

  /// The agent variables, each from the source that wins: the process, then the ones set in
  /// Crampet, then the login shell. A secret the Keychain won't give is left out, and why is
  /// returned.
  func variables(refreshingShell: Bool = false) async throws -> (
    [ResolvedVariable], keychainProblem: CrampetError?
  ) {
    let shell = await loginShell.agentVariables(refresh: refreshingShell)
    var problem: CrampetError?
    var set: [ResolvedVariable] = []
    for variable in try MachineSettings(at: settings).agentVariables ?? [] {
      let value: String?
      if variable.secret {
        do {
          value = try secrets.value(of: variable.name)
        } catch {
          (value, problem) = (nil, CrampetError(wrapping: error, code: .storageFailed))
        }
      } else {
        value = variable.value
      }
      guard let value else { continue }
      set.append(
        .init(name: variable.name, value: value, isSecret: variable.secret, source: .crampet))
    }
    let process = environment.filter { ClaudeCodeCLI.isAgentVariable($0.key) }
    func listed(_ variables: [String: String], _ source: AgentSignIn.Variable.Source)
      -> [ResolvedVariable]
    {
      variables.sorted { $0.key < $1.key }.map {
        .init(name: $0.key, value: $0.value, isSecret: $0.key.looksSecret, source: source)
      }
    }
    var resolved: [String: ResolvedVariable] = [:]
    for variable in listed(shell, .loginShell) + set + listed(process, .process) {
      resolved[variable.name] = variable
    }
    // Crampet's in the order they were added, then the others by name.
    let order = set.map(\.name) + (shell.keys.sorted() + process.keys.sorted())
    var seen: Set<String> = []
    let ordered = order.filter { seen.insert($0).inserted }.compactMap { resolved[$0] }
    return (ordered, problem)
  }

  /// How a run starts `claude`: the settings' path or the one found, in the chosen config
  /// directory, with the agent variables and the authentication they give, else the Keychain's
  /// key, else the Claude login. The Keychain is read only when the variables have neither, so a CI
  /// run never asks for it. A Keychain that can't be read counts as having no key (a denied prompt
  /// shouldn't stop a Claude login from working); Settings says why.
  func configuration() async throws -> ClaudeCodeCLI.Configuration {
    let machine = try MachineSettings(at: settings)
    let variables = Dictionary(
      try await self.variables().0.map { ($0.name, $0.value) }
    ) { $1 }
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
    let settings = (try? machine.get()) ?? MachineSettings()

    var keychainProblem: CrampetError?
    let resolved: [ResolvedVariable]
    do {
      (resolved, keychainProblem) = try await variables(refreshingShell: refreshingShell)
    } catch {
      resolved = []
    }
    let variables = Dictionary(resolved.map { ($0.name, $0.value) }) { $1 }
    let authentication = Authentication(environment: variables)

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

    var claude: Result<AgentSignIn.Claude, CrampetError>
    var login: AgentSignIn.Login
    if let previous, previous.claudePath == settings.claudeExecutable,
      previous.configDirectory == settings.configDirectory, case .success = machine
    {
      (claude, login) = (previous.claude, previous.login)
    } else {
      (claude, login) = await probe(machine)
    }
    return AgentSignIn(
      claudePath: settings.claudeExecutable, claude: claude,
      configDirectory: settings.configDirectory, hasStoredKey: stored?.isEmpty == false,
      apiKey: apiKey, cloudProvider: authentication.cloudProvider?.title, login: login,
      variables: resolved.map {
        .init(name: $0.name, value: $0.value, isSecret: $0.isSecret, source: $0.source)
      },
      keychainProblem: keychainProblem)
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
          status.isLoggedIn
            ? .signedIn(
              method: status.method?.rawValue,
              account: .init(email: status.email, plan: status.plan?.title))
            : .signedOut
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

extension String {
  /// Whether a variable read from a shell or the process holds a credential by its name, so its
  /// value isn't shown: `AWS_SECRET_ACCESS_KEY`, `ANTHROPIC_API_KEY`.
  fileprivate var looksSecret: Bool {
    ["KEY", "SECRET", "TOKEN", "PASSWORD", "CREDENTIAL"].contains { uppercased().contains($0) }
  }
}
