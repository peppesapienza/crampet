import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetEngine

/// How agents authenticate, through the use cases Settings calls, with a fake `claude` script and
/// a Keychain in memory.
struct EngineAgentsTests {
  /// A `claude` that answers `--version`, keeps its login in a `login` file beside it and writes
  /// and removes it on `auth login` and `auth logout`.
  static func fakeClaude(signedIn: Bool = true) throws -> URL {
    let folder = try TestProjects.folder()
    let script = folder.appending(path: "claude")
    try Data(
      """
      #!/bin/sh
      login="$(dirname "$0")/login"
      case "$1 $2" in
        "--version ") echo "2.1.289 (Claude Code)" ;;
        "auth login") touch "$login" ;;
        "auth logout") rm -f "$login" ;;
        "auth status")
          if [ -e "$login" ]; then echo '{"loggedIn":true,"authMethod":"claude.ai"}'
          else echo '{"loggedIn":false,"authMethod":"none"}'; fi ;;
      esac
      """.utf8
    ).write(to: script)
    try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: script.path)
    if signedIn { try Data().write(to: folder.appending(path: "login")) }
    return script
  }

  func engine(
    claude: URL? = nil, environment: [String: String] = [:], key: String? = nil
  ) throws -> (Engine, MemoryAPIKeyStore) {
    let keys = MemoryAPIKeyStore(key)
    let engine = Engine(
      configuration: EngineConfiguration(
        store: try TestProjects.folder().appending(path: "store"),
        environment: ["PATH": "/bin:/usr/bin"].merging(environment) { $1 }),
      adapters: .fake(apiKeys: keys))
    if let claude { try engine.setClaudePath(claude) }
    return (engine, keys)
  }

  @Test func aLoginAloneIsWhatAgentsUse() async throws {
    let (engine, _) = try engine(claude: try Self.fakeClaude())
    let state = await engine.agentSignIn()
    #expect(state.login == .signedIn(method: "claude.ai"))
    #expect(state.apiKey == nil && !state.hasStoredKey)
    #expect(state.credential == .claudeLogin)
    let claude = try state.claude.get()
    #expect(claude.version == "2.1.289")
    #expect(state.claudePath == claude.executable)
  }

  @Test func theKeychainsKeyComesBeforeTheLogin() async throws {
    let (engine, keys) = try engine(claude: try Self.fakeClaude())
    try engine.saveAPIKey("  sk-ant-test\n")
    #expect(try keys.key() == "sk-ant-test")
    var state = await engine.agentSignIn()
    #expect(state.credential == .apiKey(.keychain))
    #expect(state.hasStoredKey)
    #expect(state.login == .signedIn(method: "claude.ai"), "kept, to go back to")

    try engine.removeAPIKey()
    state = await engine.agentSignIn()
    #expect(state.credential == .claudeLogin)
    #expect(!state.hasStoredKey)
  }

  @Test func theEnvironmentsKeyComesBeforeTheKeychains() async throws {
    let (engine, _) = try engine(
      claude: try Self.fakeClaude(signedIn: false),
      environment: ["ANTHROPIC_API_KEY": "sk-ant-env"], key: "sk-ant-kc")
    let state = await engine.agentSignIn()
    #expect(state.credential == .apiKey(.environment))
    #expect(state.hasStoredKey)
    #expect(state.login == .signedOut)
  }

  @Test func neitherAKeyNorALoginMeansNoCredential() async throws {
    let (engine, _) = try engine(claude: try Self.fakeClaude(signedIn: false))
    #expect(await engine.agentSignIn().credential == .none)
  }

  @Test func anEmptyKeyIsRefused() throws {
    let (engine, keys) = try engine()
    let error = #expect(throws: CrampetError.self) { try engine.saveAPIKey(" \n") }
    #expect(error?.code == .invalidArguments)
    #expect(try keys.key() == nil)
  }

  @Test func aClaudePathIsKeptUntilCleared() async throws {
    let (engine, _) = try engine()
    let script = try Self.fakeClaude()
    try engine.setClaudePath(script)
    #expect(await engine.agentSignIn().claudePath == script)
    try engine.setClaudePath(nil)
    #expect(await engine.agentSignIn().claudePath == nil)
  }

  @Test func aClaudePathThatIsntAProgramIsRefused() throws {
    let (engine, _) = try engine()
    let error = #expect(throws: CrampetError.self) {
      try engine.setClaudePath(URL(filePath: "/nowhere/claude"))
    }
    #expect(error?.code == .invalidArguments)
    #expect(error?.message == "/nowhere/claude isn't a program")
  }

  @Test func aClaudePathThatWentAwayIsReported() async throws {
    let script = try Self.fakeClaude()
    let (engine, _) = try engine(claude: script)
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
    let (engine, _) = try engine(claude: try Self.fakeClaude(signedIn: false))
    #expect(try await engine.signInWithClaude().login == .signedIn(method: "claude.ai"))
    #expect(try await engine.signOutOfClaude().login == .signedOut)
  }

  @Test func settingsThatCantBeReadAreReported() async throws {
    let (engine, _) = try engine()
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
}
