import CrampetPrimitives
import CrampetProcesses
import Foundation

/// One `claude --bare -p` run: a prompt, the role's system prompt and model, the MCP tools it may
/// use, and whether it starts or resumes a conversation.
public struct ClaudeCodeTurn: Hashable, Sendable {
  public enum SystemPrompt: Hashable, Sendable {
    /// Replaces Claude Code's default system prompt.
    case replacing(String)
    /// Appended to Claude Code's default system prompt.
    case appending(String)
  }

  public enum Conversation: Hashable, Sendable {
    /// A new conversation with this id (a UUID), so callers know it before `system/init`.
    case new(UUID)
    /// Continues an earlier conversation, e.g. with the answer to `ask_user`.
    case resume(String)
  }

  /// An MCP server reachable over HTTP with a bearer token, e.g. a Crampet tool session.
  public struct MCPServer: Hashable, Sendable {
    /// The config key; Claude Code names the tools `mcp__<name>__<tool>`.
    public let name: String
    public let url: URL
    public let token: String

    public init(name: String = "crampet", url: URL, token: String) {
      self.name = name
      self.url = url
      self.token = token
    }
  }

  public var prompt: String
  public var conversation: Conversation
  public var model: String?
  public var systemPrompt: SystemPrompt?
  /// The only tools the agent gets; Claude Code's built-in tools are always off.
  public var mcpServer: MCPServer?
  /// JSON Schema for a structured final answer (Planner, Triage, Synthesiser pass).
  public var outputSchema: String?
  /// Claude Code's own spending cap for the turn (`--max-budget-usd`).
  public var maxBudgetUSD: Double?
  /// Claude Code's own cap on agentic turns (`--max-turns`, accepted but not in `--help`).
  public var maxTurns: Int?
  /// An empty directory for this agent session; the MCP config is written here.
  public var workingDirectory: URL

  public init(
    prompt: String,
    conversation: Conversation = .new(UUID()),
    model: String? = nil,
    systemPrompt: SystemPrompt? = nil,
    mcpServer: MCPServer? = nil,
    outputSchema: String? = nil,
    maxBudgetUSD: Double? = nil,
    maxTurns: Int? = nil,
    workingDirectory: URL
  ) {
    self.prompt = prompt
    self.conversation = conversation
    self.model = model
    self.systemPrompt = systemPrompt
    self.mcpServer = mcpServer
    self.outputSchema = outputSchema
    self.maxBudgetUSD = maxBudgetUSD
    self.maxTurns = maxTurns
    self.workingDirectory = workingDirectory
  }

  /// Where the MCP config (with the bearer token) is written, so the token stays off the command
  /// line.
  var mcpConfigFile: URL { workingDirectory.appending(path: ".crampet-mcp.json") }

  /// The `--mcp-config` file's contents.
  func mcpConfig() throws -> Data? {
    guard let mcpServer else { return nil }
    struct Config: Encodable {
      struct Server: Encodable {
        let type = "http"
        let url: URL
        let headers: [String: String]
      }
      let mcpServers: [String: Server]
    }
    let server = Config.Server(
      url: mcpServer.url, headers: ["Authorization": "Bearer \(mcpServer.token)"])
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
    return try encoder.encode(Config(mcpServers: [mcpServer.name: server]))
  }

  /// The `claude` arguments. The prompt comes right after `-p`: the options that take several
  /// values (`--tools`, `--allowedTools`, `--mcp-config`) would swallow a trailing one.
  ///
  /// - Parameter bare: `--bare`, except for a developer's subscription login (OAuth), which
  ///   `--bare` never reads.
  /// - Throws: `INVALID_ARGS` when the prompt starts with "-" and would parse as an option.
  func arguments(bare: Bool = true) throws -> [String] {
    guard !prompt.hasPrefix("-") else {
      throw CrampetError(code: .invalidArguments, message: "A prompt can't start with \"-\"")
    }
    var arguments =
      (bare ? ["--bare"] : []) + [
        "-p", prompt,
        "--output-format", "stream-json", "--verbose",
        "--permission-mode", "dontAsk",
        "--tools", "",
      ]
    switch conversation {
    case .new(let id): arguments += ["--session-id", id.uuidString.lowercased()]
    case .resume(let id): arguments += ["--resume", id]
    }
    if let model { arguments += ["--model", model] }
    switch systemPrompt {
    case .replacing(let text): arguments += ["--system-prompt", text]
    case .appending(let text): arguments += ["--append-system-prompt", text]
    case nil: break
    }
    if let outputSchema { arguments += ["--json-schema", outputSchema] }
    if let maxBudgetUSD { arguments += ["--max-budget-usd", String(maxBudgetUSD)] }
    if let maxTurns { arguments += ["--max-turns", String(maxTurns)] }
    if let mcpServer {
      arguments += [
        "--strict-mcp-config", "--mcp-config", mcpConfigFile.path,
        "--allowedTools", "mcp__\(mcpServer.name)__*",
      ]
    } else {
      arguments += ["--strict-mcp-config"]
    }
    return arguments
  }
}

extension ProcessCommand {
  /// `claude` running `turn`, with only the environment `configuration` allows.
  init(
    claudeCode configuration: ClaudeCodeConfiguration, turn: ClaudeCodeTurn,
    environment: [String: String]
  ) throws {
    self.init(
      configuration.executable, try turn.arguments(bare: configuration.authentication.isBare),
      environment: configuration.environment(inheriting: environment),
      inheritsEnvironment: false, currentDirectory: turn.workingDirectory)
  }
}
