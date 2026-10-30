import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetEngine

/// How agents authenticate, through the use cases Settings calls, with a fake `claude` script, a
/// Keychain in memory and a fake login shell.
struct EngineAgentsTests {
  static let signedIn = AgentSignIn.Login.signedIn(
    .init(email: "me@example.com", plan: "Claude Max"))

  /// A `claude` that answers `--version` and keeps one login per config directory: a `login` file
  /// in `CLAUDE_CONFIG_DIR`, or beside it for the user's own (`~/.claude`), written and removed on
  /// `auth login` and `auth logout`.
  static func fakeClaude(signedIn: Bool = true) throws -> URL {
    let folder = try TestProjects.folder()
    let script = folder.appending(path: "claude")
    try Data(
      """
      #!/bin/sh
      login="${CLAUDE_CONFIG_DIR:-$(dirname "$0")}/login"
      case "$1 $2" in
        "--version ") echo "2.1.289 (Claude Code)" ;;
        "auth login") touch "$login" ;;
        "auth logout") rm -f "$login" ;;
        "auth status")
          if [ -e "$login" ]; then
            echo '{"loggedIn":true,"authMethod":"claude.ai","email":"me@example.com","subscriptionType":"max"}'
          else echo '{"loggedIn":false,"authMethod":"none"}'; fi ;;
      esac
      """.utf8
    ).write(to: script)
    try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: script.path)
    if signedIn { try Data().write(to: folder.appending(path: "login")) }
    return script
  }

  func engine(
    claude: URL? = nil, environment: [String: String] = [:], key: String? = nil,
    secrets: MemoryAgentSecretStore = MemoryAgentSecretStore(),
    shell: FakeLoginShell = FakeLoginShell()
  ) async throws -> (Engine, MemoryAPIKeyStore) {
    let keys = MemoryAPIKeyStore(key)
    let engine = Engine(
      configuration: EngineConfiguration(
        store: try TestProjects.folder().appending(path: "store"),
        environment: ["PATH": "/bin:/usr/bin"].merging(environment) { $1 }),
      adapters: .fake(apiKeys: keys, agentSecrets: secrets, loginShell: shell))
    if let claude { try await engine.setClaudePath(claude) }
    return (engine, keys)
  }

  @Test func aLoginAloneIsWhatAgentsUse() async throws {
    let (engine, _) = try await engine(claude: try Self.fakeClaude())
    let state = await engine.agentSignIn()
    #expect(state.login == Self.signedIn)
    #expect(state.apiKey == nil && !state.hasStoredKey)
    #expect(state.credential == .claudeLogin)
    let claude = try state.claude.get()
    #expect(claude.version == "2.1.289")
    #expect(state.claudePath == claude.executable)
  }

  @Test func theKeychainsKeyComesBeforeTheLogin() async throws {
    let (engine, keys) = try await engine(claude: try Self.fakeClaude())
    try await engine.saveAPIKey("  sk-ant-test\n")
    #expect(try keys.key() == "sk-ant-test")
    var state = await engine.agentSignIn()
    #expect(state.credential == .apiKey(.keychain))
    #expect(state.hasStoredKey)
    #expect(state.login == Self.signedIn, "kept, to go back to")

    try await engine.removeAPIKey()
    state = await engine.agentSignIn()
    #expect(state.credential == .claudeLogin)
    #expect(!state.hasStoredKey)
  }

  @Test func theEnvironmentsKeyComesBeforeTheKeychains() async throws {
    let (engine, _) = try await engine(
      claude: try Self.fakeClaude(signedIn: false),
      environment: ["ANTHROPIC_API_KEY": "sk-ant-env"], key: "sk-ant-kc")
    let state = await engine.agentSignIn()
    #expect(state.credential == .apiKey(.environment))
    #expect(state.hasStoredKey)
    #expect(state.login == .signedOut)
  }

  @Test func neitherAKeyNorALoginMeansNoCredential() async throws {
    let (engine, _) = try await engine(claude: try Self.fakeClaude(signedIn: false))
    #expect(await engine.agentSignIn().credential == .missing)
  }

  @Test func anEmptyKeyIsRefused() async throws {
    let (engine, keys) = try await engine()
    let error = await #expect(throws: CrampetError.self) { try await engine.saveAPIKey(" \n") }
    #expect(error?.code == .invalidArguments)
    #expect(try keys.key() == nil)
  }

  @Test func aClaudePathIsKeptUntilCleared() async throws {
    let (engine, _) = try await engine()
    let script = try Self.fakeClaude()
    try await engine.setClaudePath(script)
    #expect(await engine.agentSignIn().claudePath == script)
    try await engine.setClaudePath(nil)
    #expect(await engine.agentSignIn().claudePath == nil)
  }

  @Test func aClaudePathThatIsntAProgramIsRefused() async throws {
    let (engine, _) = try await engine()
    let error = await #expect(throws: CrampetError.self) {
      try await engine.setClaudePath(URL(filePath: "/nowhere/claude"))
    }
    #expect(error?.code == .agentBackendUnavailable)
    #expect(error?.message == "/nowhere/claude isn't a program")
  }

  @Test func aClaudePathThatWentAwayIsReported() async throws {
    let script = try Self.fakeClaude()
    let (engine, _) = try await engine(claude: script)
    try FileManager.default.removeItem(at: script)
    let state = await engine.agentSignIn()
    guard case .failure(let error) = state.claude else {
      Issue.record("found claude")
      return
    }
    #expect(error.code == .agentBackendUnavailable)
    #expect(state.login == .unknown)
    #expect(state.claudePath == script, "so Settings can show it and clear it")
  }

  @Test func signingInAndOutChangesTheLogin() async throws {
    let (engine, _) = try await engine(claude: try Self.fakeClaude(signedIn: false))
    try await engine.signInWithClaude()
    #expect(await engine.agentSignIn().login == Self.signedIn)
    try await engine.signOutOfClaude()
    #expect(await engine.agentSignIn().login == .signedOut)
  }

  @Test func anEarlierAnswerIsReusedWhileClaudeIsTheSame() async throws {
    let script = try Self.fakeClaude()
    let (engine, _) = try await engine(claude: script)
    let first = await engine.agentSignIn()
    // The program is gone, so only a reused answer can still know its version.
    try FileManager.default.removeItem(at: script)

    try await engine.saveAPIKey("sk-ant-test")
    let second = await engine.agentSignIn(reusing: first)
    #expect(try second.claude.get().version == "2.1.289")
    #expect(second.login == first.login)
    #expect(second.credential == .apiKey(.keychain))

    let fresh = await engine.agentSignIn()
    guard case .failure = fresh.claude else {
      Issue.record("asked claude again without reusing")
      return
    }
  }

  @Test func anotherClaudePathIsNotReused() async throws {
    let (engine, _) = try await engine(claude: try Self.fakeClaude())
    let first = await engine.agentSignIn()
    try await engine.setClaudePath(try Self.fakeClaude(signedIn: false))
    let second = await engine.agentSignIn(reusing: first)
    #expect(second.login == .signedOut)
  }

  @Test func aKeychainThatCantBeReadIsReportedAndDoesntStopTheLogin() async throws {
    let keys = FailingAPIKeyStore()
    let engine = Engine(
      configuration: EngineConfiguration(
        store: try TestProjects.folder().appending(path: "store"),
        environment: ["PATH": "/bin:/usr/bin"]),
      adapters: .fake(apiKeys: keys))
    try await engine.setClaudePath(try Self.fakeClaude())

    let state = await engine.agentSignIn()
    #expect(state.keychainProblem?.code == .storageFailed)
    #expect(!state.hasStoredKey)
    #expect(state.credential == .claudeLogin)
    #expect(try await engine.claudeSetup.configuration().authentication == .claudeLogin)
  }

  @Test func theKeychainIsntReadWhenTheEnvironmentHasAKey() async throws {
    let (engine, keys) = try await engine(
      claude: try Self.fakeClaude(), environment: ["ANTHROPIC_API_KEY": "sk-ant-env"],
      key: "sk-ant-kc")
    #expect(try await engine.claudeSetup.configuration().authentication == .apiKey("sk-ant-env"))
    #expect(keys.reads == 0)
  }

  @Test func clearingTheClaudePathNeedsNoClaude() async throws {
    let (engine, _) = try await engine(environment: ["HOME": "/nonexistent"])
    try await engine.setClaudePath(nil)
  }

  @Test func settingsThatCantBeReadAreReported() async throws {
    let (engine, _) = try await engine()
    let file = engine.configuration.store.appending(path: "settings.json")
    try FileManager.default.createDirectory(
      at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data("{".utf8).write(to: file)
    let state = await engine.agentSignIn()
    guard case .failure(let error) = state.claude else {
      Issue.record("found claude")
      return
    }
    #expect(error.code == .storageFailed)
  }

  // MARK: - Config directory (ADR-0017)

  @Test func agentsRunOnTheUsersOwnLoginByDefault() async throws {
    let (engine, _) = try await engine(claude: try Self.fakeClaude())
    let state = await engine.agentSignIn()
    #expect(state.configDirectory == nil)
    #expect(state.configDirectoryName == "~/.claude")
    #expect(try await engine.claudeSetup.configuration().configDirectory == nil)
  }

  @Test func anotherConfigDirectoryHasALoginOfItsOwn() async throws {
    let (engine, _) = try await engine(claude: try Self.fakeClaude())
    let directory = try TestProjects.folder().appending(path: "agents", directoryHint: .isDirectory)
    try await engine.setClaudeConfigDirectory(directory)
    var state = await engine.agentSignIn()
    #expect(state.configDirectory?.path == directory.path)
    #expect(state.login == .signedOut)

    try await engine.signInWithClaude()
    #expect(await engine.agentSignIn().login == Self.signedIn)
    #expect(try await engine.claudeLoginCommand().contains("CLAUDE_CONFIG_DIR="))

    try await engine.setClaudeConfigDirectory(nil)
    state = await engine.agentSignIn()
    #expect(state.login == Self.signedIn, "the user's own login is untouched")
    #expect(try await !engine.claudeLoginCommand().contains("CLAUDE_CONFIG_DIR"))
  }

  @Test func choosingTheUsersOwnDirectoryIsTheDefault() async throws {
    let (engine, _) = try await engine()
    try await engine.setClaudeConfigDirectory(URL.homeDirectory.appending(path: ".claude"))
    #expect(await engine.agentSignIn().configDirectory == nil)
  }

  @Test func aConfigDirectoryThatIsAFileIsRefused() async throws {
    let (engine, _) = try await engine()
    let file = try TestProjects.folder().appending(path: "file")
    try Data().write(to: file)
    let error = await #expect(throws: CrampetError.self) {
      try await engine.setClaudeConfigDirectory(file)
    }
    #expect(error?.code == .invalidArguments)
  }

  // MARK: - Agent variables (ADR-0017)

  @Test func aSecretVariableGoesToTheKeychainAndIsNeverShown() async throws {
    let secrets = MemoryAgentSecretStore()
    let (engine, _) = try await engine(claude: try Self.fakeClaude(), secrets: secrets)
    try await engine.setAgentVariable(
      name: "ANTHROPIC_BASE_URL", value: "https://gw", isSecret: false)
    try await engine.setAgentVariable(name: "GATEWAY_TOKEN", value: "tok-123", isSecret: true)

    let state = await engine.agentSignIn()
    #expect(
      state.variables == [
        .init(name: "ANTHROPIC_BASE_URL", value: "https://gw", isSecret: false, source: .crampet),
        .init(name: "GATEWAY_TOKEN", value: nil, isSecret: true, source: .crampet),
      ])
    #expect(secrets.stored == ["GATEWAY_TOKEN": "tok-123"])
    let settings = try String(
      contentsOf: engine.configuration.store.appending(path: "settings.json"), encoding: .utf8)
    #expect(!settings.contains("tok-123"))

    let configuration = try await engine.claudeSetup.configuration()
    #expect(configuration.variables["GATEWAY_TOKEN"] == "tok-123")
    #expect(configuration.variables["ANTHROPIC_BASE_URL"] == "https://gw")

    try await engine.removeAgentVariable(named: "GATEWAY_TOKEN")
    #expect(secrets.stored.isEmpty)
    #expect(await engine.agentSignIn().variables.map(\.name) == ["ANTHROPIC_BASE_URL"])
  }

  @Test func aSecretThatBecomesPlainLeavesTheKeychain() async throws {
    let secrets = MemoryAgentSecretStore()
    let (engine, _) = try await engine(secrets: secrets)
    try await engine.setAgentVariable(name: "AWS_REGION", value: "eu-west-1", isSecret: true)
    try await engine.setAgentVariable(name: "AWS_REGION", value: "eu-west-2", isSecret: false)
    #expect(secrets.stored.isEmpty)
    #expect(await engine.agentSignIn().variables.map(\.value) == ["eu-west-2"])
  }

  @Test func aCredentialIsASecretEvenUnticked() async throws {
    let secrets = MemoryAgentSecretStore()
    let (engine, _) = try await engine(secrets: secrets)
    try await engine.setAgentVariable(
      name: "ANTHROPIC_API_KEY", value: "sk-ant-plain", isSecret: false)
    #expect(secrets.stored == ["ANTHROPIC_API_KEY": "sk-ant-plain"])
    let settings = try String(
      contentsOf: engine.configuration.store.appending(path: "settings.json"), encoding: .utf8)
    #expect(!settings.contains("sk-ant-plain"))
    #expect(try await engine.agentVariables().map(\.isSecret) == [true])
  }

  @Test func listingReadsNoSecretAndALockedOneStaysListed() async throws {
    let saved = MemoryAgentSecretStore()
    let (setUp, _) = try await engine(secrets: saved)
    try await setUp.setAgentVariable(name: "GATEWAY_TOKEN", value: "tok", isSecret: true)

    let locked = MemoryAgentSecretStore(saved.stored, isLocked: true)
    let engine = Engine(
      configuration: setUp.configuration,
      adapters: .fake(
        apiKeys: MemoryAPIKeyStore(nil), agentSecrets: locked, loginShell: FakeLoginShell()))
    #expect(try await engine.agentVariables().map(\.name) == ["GATEWAY_TOKEN"])
    #expect(await engine.agentSignIn().variables.map(\.name) == ["GATEWAY_TOKEN"])
    #expect(locked.reads == 0)

    let error = await #expect(throws: CrampetError.self) {
      try await engine.claudeSetup.configuration()
    }
    #expect(error?.code == .storageFailed)
    #expect(error?.message.hasPrefix("Can't read GATEWAY_TOKEN from the Keychain") == true)
  }

  @Test(arguments: ["CLAUDE_CONFIG_DIR", "HOME", "PATH"])
  func aVariableCrampetSetsItselfIsRefused(_ name: String) async throws {
    let (engine, _) = try await engine()
    let error = await #expect(throws: CrampetError.self) {
      try await engine.setAgentVariable(name: name, value: "/tmp/x", isSecret: false)
    }
    #expect(error?.code == .invalidArguments)
  }

  @Test(arguments: ["", "1ABC", "MY-VAR", "A B"])
  func aNameThatIsntAVariablesIsRefused(_ name: String) async throws {
    let (engine, _) = try await engine()
    let error = await #expect(throws: CrampetError.self) {
      try await engine.setAgentVariable(name: name, value: "x", isSecret: false)
    }
    #expect(error?.code == .invalidArguments)
  }

  @Test func bedrockVariablesComeFirst() async throws {
    let (engine, _) = try await engine(claude: try Self.fakeClaude(), key: "sk-ant-kc")
    try await engine.setAgentVariable(name: "CLAUDE_CODE_USE_BEDROCK", value: "1", isSecret: false)
    try await engine.setAgentVariable(name: "AWS_REGION", value: "eu-west-1", isSecret: false)
    let state = await engine.agentSignIn()
    #expect(state.credential == .cloudProvider("Amazon Bedrock"))
    #expect(state.apiKey == nil && state.hasStoredKey)
    #expect(
      try await engine.claudeSetup.configuration().authentication
        == .cloudProvider(["CLAUDE_CODE_USE_BEDROCK": "1", "AWS_REGION": "eu-west-1"]))
  }

  @Test func theLoginShellsKeyIsUsedAndOnlyItsAgentVariables() async throws {
    let shell = FakeLoginShell(["ANTHROPIC_API_KEY": "sk-ant-shell"])
    let (engine, _) = try await engine(claude: try Self.fakeClaude(), shell: shell)
    let state = await engine.agentSignIn()
    #expect(state.credential == .apiKey(.environment))
    #expect(
      state.variables == [
        .init(name: "ANTHROPIC_API_KEY", value: nil, isSecret: true, source: .loginShell)
      ])
    #expect(
      try await engine.claudeSetup.configuration().authentication == .apiKey("sk-ant-shell"))
  }

  @Test func theProcessWinsOverCrampetWhichWinsOverTheShell() async throws {
    let shell = FakeLoginShell(["AWS_REGION": "us-east-1", "AWS_PROFILE": "shell"])
    let (engine, _) = try await engine(
      environment: ["AWS_PROFILE": "process", "UNRELATED_TOKEN": "x"], shell: shell)
    try await engine.setAgentVariable(name: "AWS_REGION", value: "eu-west-1", isSecret: false)
    try await engine.setAgentVariable(name: "AWS_PROFILE", value: "crampet", isSecret: false)
    let variables = await engine.agentSignIn().variables
    #expect(
      variables == [
        .init(name: "AWS_REGION", value: "eu-west-1", isSecret: false, source: .crampet),
        .init(name: "AWS_PROFILE", value: "process", isSecret: false, source: .process),
      ])
  }

  @Test func checkingAgainReadsTheShellAgain() async throws {
    let shell = FakeLoginShell()
    let (engine, _) = try await engine(shell: shell)
    _ = await engine.agentSignIn()
    #expect(shell.refreshes == 0)
    shell.export(["ANTHROPIC_API_KEY": "sk-new"])
    #expect(await engine.agentSignIn(refreshingShell: true).credential == .apiKey(.environment))
    #expect(shell.refreshes == 1)
  }
}
