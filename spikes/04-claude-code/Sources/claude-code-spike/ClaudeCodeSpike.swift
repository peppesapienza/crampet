import CrampetAgentTools
import CrampetAgents
import Foundation

/// Spike S4: Claude Code integration. Runs `claude --bare -p` through `ClaudeCodeCLI` against
/// placeholder MCP tools and checks the behaviour Crampet relies on. See docs/spikes/04-claude-code.md.
///
///     claude-code-spike serve                  # host the placeholder tools, print a --mcp-config
///     claude-code-spike run [--model M] [scenario …]
///
/// Every scenario except `connect` needs credentials: ANTHROPIC_API_KEY (under --bare) or else the
/// Claude login of Crampet's config directory (~/Library/Application Support/Crampet/claude),
/// made once with the `claude auth login` command `run` prints. Output: .build/spike-04/.
@main
struct ClaudeCodeSpike {
  static let repo = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
  static let output = repo.appending(path: ".build/spike-04", directoryHint: .isDirectory)

  static func main() async throws {
    var arguments = Array(CommandLine.arguments.dropFirst())
    guard let mode = arguments.first else {
      print("usage: claude-code-spike serve | run [--model M] [scenario …]")
      return
    }
    arguments.removeFirst()
    switch mode {
    case "serve":
      try await serve()
    case "run":
      var model = "claude-haiku-4-5"
      if let index = arguments.firstIndex(of: "--model") {
        model = arguments[index + 1]
        arguments.removeSubrange(index...index + 1)
      }
      try await run(scenarios: arguments, model: model)
    default:
      print("unknown mode \(mode)")
    }
  }

  /// Hosts the placeholder tools and prints a `--mcp-config` for them, until interrupted.
  static func serve() async throws {
    let server = AgentToolServer()
    let endpoint = try await server.openSession(try PlaceholderTools().tools())
    print(
      #"{"mcpServers":{"crampet":{"type":"http","url":"\#(endpoint.url.absoluteString)","#
        + #""headers":{"Authorization":"Bearer \#(endpoint.token)"}}}}"#)
    fflush(stdout)
    while true { try await Task.sleep(for: .seconds(3600)) }
  }

  static func run(scenarios names: [String], model: String) async throws {
    guard let executable = ClaudeCodeCLI.Configuration.findExecutable() else {
      print("claude not found")
      return
    }
    let environment = ProcessInfo.processInfo.environment
    let key = environment["ANTHROPIC_API_KEY"]
    let backend = ClaudeCodeCLI(
      configuration: ClaudeCodeCLI.Configuration(
        executable: executable, authentication: key.map { .apiKey($0) } ?? .claudeLogin))
    var authentication: ClaudeCodeCLI.Configuration.Authentication? = backend.configuration
      .authentication
    if key == nil {
      let login = try await backend.loginStatus()
      if login.isLoggedIn {
        narrate(
          "▸ Using the \(login.method?.rawValue ?? "unknown") login of \(backend.configuration.configDirectory?.path ?? "~/.claude")"
        )
      } else {
        narrate(
          """
          ▸ No ANTHROPIC_API_KEY, and Crampet's config directory has no Claude login. Sign in once \
          (Anthropic's own flow), then run again:
              \(backend.configuration.loginCommand)
          """)
        authentication = nil
      }
    }
    try? FileManager.default.removeItem(at: output)
    try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)

    let lab = Lab(backend: backend, tools: AgentToolServer(), output: output, model: model)

    let selected = names.isEmpty ? Scenario.all.map(\.name) : names
    var reports: [String] = []
    for scenario in Scenario.all where selected.contains(scenario.name) {
      if scenario.needsModel, authentication == nil {
        narrate("▸ \(scenario.name): skipped (no credentials)")
        reports.append(
          "## ⏭ \(scenario.name)\n\nSkipped: no ANTHROPIC_API_KEY and no Claude login.\n")
        continue
      }
      narrate("▸ \(scenario.name)")
      do {
        let report = try await scenario.run(lab)
        narrate(report.summary)
        reports.append(report.markdown)
      } catch {
        narrate("  ✘ \(error)")
        reports.append("## ✘ \(scenario.name)\n\n`\(error)`\n")
      }
    }
    await lab.tools.stop()

    let header = """
      # Spike S4 report

      Claude Code at `\(executable.path)`, model `\(model)`, \(Date.now.formatted()).
      Authentication: \(authentication.map(\.label) ?? "none").


      """
    let report = header + reports.joined(separator: "\n")
    try report.write(to: output.appending(path: "report.md"), atomically: true, encoding: .utf8)
    print("\n" + report)
  }
}

func narrate(_ line: String) {
  FileHandle.standardError.write(Data((line + "\n").utf8))
}

extension ClaudeCodeCLI.Configuration.Authentication {
  var label: String {
    switch self {
    case .apiKey: "API key, --bare"
    case .cloudProvider: "Bedrock or Vertex, --bare"
    case .claudeLogin: "Claude login in Crampet's config directory, no --bare"
    }
  }
}
