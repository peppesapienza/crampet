import ArgumentParser
import CrampetEngine
import CrampetPrimitives
import Foundation

/// `crampet auth`: how agents sign in, as the app's Settings shows and changes it (ADR-0017).
struct AuthCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "auth",
    abstract: "Show and change how agents sign in: variables, an API key or a Claude login.",
    discussion: """
      Agents use the first that's set up: Bedrock or Vertex, or ANTHROPIC_API_KEY, among the \
      agent variables; then the API key the app saved in the Keychain; then the Claude login in \
      the config directory, by default your own ~/.claude. Runs without agents need none of it.
      """,
    subcommands: [Status.self, Login.self, Logout.self, ConfigDir.self, Env.self],
    defaultSubcommand: Status.self
  )

  struct Status: AsyncParsableCommand {
    static let configuration = CommandConfiguration(
      abstract: "Show what agents would sign in with, in order.")

    @Flag(help: "Also send one minimal request with it, as `crampet doctor` does.")
    var check = false

    func run() async throws {
      let engine = Engine()
      let state = await engine.agentSignIn()
      print("Agents would use  \(state.credential.title)")
      for (rank, row) in state.rows.enumerated() {
        print(
          "  \(rank + 1) \(row.title.padding(toLength: 22, withPad: " ", startingAt: 0)) \(row.status)"
        )
      }
      print("    config dir             \(state.configDirectoryDescription)")
      switch state.claude {
      case .success(let claude):
        print(
          "Claude Code  \(claude.version ?? "?") at \(claude.executable.path(percentEncoded: false))"
        )
      case .failure(let error):
        print("Claude Code  \(error.message)")
      }
      guard check else { return }
      print("\nSending a test request…")
      try await engine.testAgentSignIn()
      print("Claude answered.")
    }
  }

  struct Login: AsyncParsableCommand {
    static let configuration = CommandConfiguration(
      abstract: "Sign in with your Claude account, in the browser, into the config directory.")

    func run() async throws {
      let engine = Engine()
      print("Opening Claude Code's sign-in in your browser…")
      print("No browser? Run `\(try await engine.claudeLoginCommand())` yourself.")
      try await engine.signInWithClaude()
      print("Signed in: \(await engine.agentSignIn().login.title).")
    }
  }

  struct Logout: AsyncParsableCommand {
    static let configuration = CommandConfiguration(
      abstract: "Sign out of the Claude login in the config directory.",
      discussion: """
        With the default ~/.claude, that's your own `claude` login too.
        """)

    func run() async throws {
      let engine = Engine()
      try await engine.signOutOfClaude()
      print("Signed out of \(await engine.agentSignIn().configDirectoryDescription).")
    }
  }

  struct ConfigDir: AsyncParsableCommand {
    static let configuration = CommandConfiguration(
      commandName: "config-dir",
      abstract: "Show or choose the CLAUDE_CONFIG_DIR agents run with.",
      discussion: """
        By default agents use your own ~/.claude, its login, hooks, CLAUDE.md and plugins. \
        Another directory has a login of its own (`crampet auth login`) and none of your setup.
        """)

    @Argument(help: "The directory to use.", completion: .directory)
    var directory: String?

    @Flag(name: .customLong("default"), help: "Go back to your own ~/.claude.")
    var useDefault = false

    @Flag(help: "Use Crampet's own directory, which keeps your setup out of the agents.")
    var isolated = false

    func validate() throws {
      guard [directory != nil, useDefault, isolated].filter(\.self).count <= 1 else {
        throw ValidationError("Give a directory, --default or --isolated, not more than one.")
      }
    }

    func run() async throws {
      let engine = Engine()
      if useDefault || isolated || directory != nil {
        let chosen: URL? =
          if isolated {
            engine.isolatedClaudeConfigDirectory
          } else {
            directory.map { URL(filePath: $0, directoryHint: .isDirectory).absoluteURL }
          }
        try await engine.setClaudeConfigDirectory(chosen)
      }
      let state = await engine.agentSignIn()
      print("Agents use \(state.configDirectoryDescription): \(state.login.title)")
      if case .signedOut = state.login {
        print("hint: run `crampet auth login` to sign in there")
      }
    }
  }

  struct Env: AsyncParsableCommand {
    static let configuration = CommandConfiguration(
      abstract: "List, set and remove the agents' variables.",
      discussion: """
        Agents get the auth variables your login shell exports (ANTHROPIC_API_KEY, Bedrock's and \
        Vertex's), then the ones set here, which win; a variable set for one command wins over \
        both. A secret's value goes to the Keychain and is never shown.
        """,
      subcommands: [List.self, Set.self, Unset.self],
      defaultSubcommand: List.self)

    struct List: AsyncParsableCommand {
      static let configuration = CommandConfiguration(
        abstract: "List the agents' variables and where each comes from.")

      func run() async throws {
        let variables = try await Engine().agentVariables()
        guard !variables.isEmpty else {
          print("None. Set one with `crampet auth env set NAME=value`.")
          return
        }
        let width = variables.map(\.name.count).max() ?? 0
        for variable in variables {
          print(
            variable.name.padding(toLength: width + 2, withPad: " ", startingAt: 0)
              + (variable.value ?? "(secret)") + "  · " + variable.source.title)
        }
      }
    }

    struct Set: AsyncParsableCommand {
      static let configuration = CommandConfiguration(
        abstract: "Set agent variables: NAME=value, or NAME --secret to type a secret's value.")

      @Argument(help: "NAME=value, or NAME with --secret.")
      var assignments: [String]

      @Flag(help: "Keep the value in the Keychain; without a value, it's asked for, unechoed.")
      var secret = false

      func run() async throws {
        let engine = Engine()
        for assignment in assignments {
          let (name, given) = try Self.parse(assignment)
          let value: String
          if let given {
            value = given
          } else if secret, let typed = Self.readSecret(name) {
            value = typed
          } else {
            throw ValidationError("\(name) has no value: write \(name)=value, or add --secret")
          }
          try await engine.setAgentVariable(name: name, value: value, isSecret: secret)
          let isSecret = secret || AgentSignIn.Variable.isAlwaysSecret(name)
          print(isSecret ? "Set \(name) (in the Keychain)" : "Set \(name)")
        }
      }

      /// `NAME=value` as its name and value (`NAME=` is an empty one), `NAME` as a name alone.
      static func parse(_ assignment: String) throws -> (name: String, value: String?) {
        let parts = assignment.split(
          separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
        guard let name = parts.first, !name.isEmpty else {
          throw ValidationError("`\(assignment)` has no name: write NAME=value")
        }
        return (String(name), parts.count == 2 ? String(parts[1]) : nil)
      }

      private static func readSecret(_ name: String) -> String? {
        var buffer = [CChar](repeating: 0, count: 4096)
        guard readpassphrase("\(name) (hidden): ", &buffer, buffer.count, RPP_ECHO_OFF) != nil
        else { return nil }
        let value = String(decoding: buffer.prefix { $0 != 0 }.map(UInt8.init), as: UTF8.self)
        return value.isEmpty ? nil : value
      }
    }

    struct Unset: AsyncParsableCommand {
      static let configuration = CommandConfiguration(
        abstract: "Remove agent variables set with `crampet auth env set`.")

      @Argument(help: "The variables' names.")
      var names: [String]

      func run() async throws {
        let engine = Engine()
        for name in names {
          try await engine.removeAgentVariable(named: name)
          print("Removed \(name)")
        }
      }
    }
  }
}

extension AgentSignIn {
  /// The sign-in order's three rows, as `crampet auth status` prints them.
  fileprivate var rows: [(title: String, status: String)] {
    let signing = variables.first { $0.name == signingVariable }
    let environment =
      if let cloudProvider {
        "\(cloudProvider) (\(variables.count) variables)"
      } else if let signingVariable {
        "\(signingVariable) (\(signing?.source.title ?? "set"))"
      } else {
        variables.isEmpty ? "none" : "\(variables.count) variables, none that sign in"
      }
    let key = hasStoredKey ? "saved in the Keychain" : "none in the Keychain"
    return [
      ("Environment variables", environment), ("API key", key), ("Claude account", login.title),
    ]
  }

  fileprivate var configDirectoryDescription: String {
    configDirectory == nil ? "~/.claude (your own, the default)" : configDirectoryName
  }
}

extension AgentSignIn.Credential {
  fileprivate var title: String {
    switch self {
    case .cloudProvider(let name): name
    case .apiKey(.environment): "ANTHROPIC_API_KEY from the environment"
    case .apiKey(.keychain): "the API key in the Keychain"
    case .claudeLogin: "the Claude account"
    case .missing: "nothing: set a variable, save a key or run `crampet auth login`"
    }
  }
}

extension AgentSignIn.Login {
  fileprivate var title: String {
    switch self {
    case .signedIn(let account): (["signed in"] + account.details).joined(separator: " · ")
    case .signedOut: "signed out"
    case .unknown: "unknown (Claude Code didn't answer)"
    }
  }
}

extension AgentSignIn.Variable.Source {
  fileprivate var title: String {
    switch self {
    case .loginShell: "login shell"
    case .crampet: "set in Crampet"
    case .process: "this command's environment"
    }
  }
}
