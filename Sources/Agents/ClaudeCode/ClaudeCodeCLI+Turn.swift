import CrampetPrimitives
import Foundation

extension ClaudeCodeCLI {
  /// One `claude -p` run: a prompt, the role's system prompt and model, the MCP tools it may use,
  /// and whether it starts or resumes a conversation.
  public struct Turn: Hashable, Sendable {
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

    public let prompt: String
    public let conversation: Conversation
    public let model: ClaudeModel?
    public let systemPrompt: SystemPrompt?
    /// The only tools the agent gets; Claude Code's built-in tools are always off.
    public let mcpServer: MCPServer?
    /// JSON Schema for a structured final answer (Planner, Triage, Synthesiser pass).
    public let outputSchema: String?
    /// Claude Code's own spending cap for the turn (`--max-budget-usd`).
    public let maxBudgetUSD: Double?
    /// Claude Code's own cap on agentic turns (`--max-turns`, accepted but not in `--help`).
    public let maxTurns: Int?
    /// An empty directory for this agent session; the MCP config is written here.
    public let workingDirectory: URL

    public init(
      prompt: String,
      conversation: Conversation = .new(UUID()),
      model: ClaudeModel? = nil,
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

    /// Where `claude`'s stderr is written, for the error when it exits without a result.
    var errorLogFile: URL { workingDirectory.appending(path: ".crampet-claude-stderr.log") }

    /// Creates the working directory and writes the MCP config into it, owner-only since it holds
    /// the tool session's token.
    ///
    /// - Throws: `INTERNAL` when the directory or the config can't be written.
    func prepareWorkingDirectory() throws {
      try FileManager.default.ensureDirectory(at: workingDirectory)
      guard let mcpConfig = try mcpConfig() else { return }
      try? FileManager.default.removeItem(at: mcpConfigFile)
      guard
        FileManager.default.createFile(
          atPath: mcpConfigFile.path, contents: mcpConfig, attributes: [.posixPermissions: 0o600])
      else {
        throw CrampetError(
          code: .internal, message: "Can't write the MCP config to \(mcpConfigFile.path)")
      }
    }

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

    /// The `claude` arguments for the turn itself; how it authenticates (`--bare`) is the
    /// configuration's. The prompt comes right after `-p`: the options that take several values
    /// (`--tools`, `--allowedTools`, `--mcp-config`) would swallow a trailing one.
    ///
    /// - Throws: `INVALID_ARGS` when the prompt starts with "-" and would parse as an option.
    func arguments() throws -> [String] {
      guard !prompt.hasPrefix("-") else {
        throw CrampetError(code: .invalidArguments, message: "A prompt can't start with \"-\"")
      }
      var arguments = [
        "-p", prompt,
        "--output-format", "stream-json", "--verbose",
        "--permission-mode", "dontAsk",
        "--tools", "",
      ]
      switch conversation {
      case .new(let id): arguments += ["--session-id", id.uuidString.lowercased()]
      case .resume(let id): arguments += ["--resume", id]
      }
      if let model { arguments += ["--model", model.rawValue] }
      switch systemPrompt {
      case .replacing(let text): arguments += ["--system-prompt", text]
      case .appending(let text): arguments += ["--append-system-prompt", text]
      case nil: break
      }
      if let outputSchema { arguments += ["--json-schema", outputSchema] }
      if let maxBudgetUSD { arguments += ["--max-budget-usd", String(maxBudgetUSD)] }
      if let maxTurns { arguments += ["--max-turns", String(maxTurns)] }
      arguments += ["--strict-mcp-config"]
      if let mcpServer {
        arguments += [
          "--mcp-config", mcpConfigFile.path, "--allowedTools", "mcp__\(mcpServer.name)__*",
        ]
      }
      return arguments
    }
  }
}

extension ClaudeCodeCLI.Turn.MCPServer: CustomStringConvertible, CustomDebugStringConvertible,
  CustomReflectable
{
  /// Leaves out the token, so logs and test failures can't leak it.
  public var description: String { "MCPServer(name: \(name), url: \(url), token: <redacted>)" }
  public var debugDescription: String { description }
  public var customMirror: Mirror { Mirror(self, children: ["name": name, "url": url]) }
}
