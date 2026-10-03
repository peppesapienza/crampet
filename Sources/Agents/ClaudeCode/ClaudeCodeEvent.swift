import Foundation

/// One line of `claude --output-format stream-json`, reduced to what Crampet uses.
///
/// Decoding is tolerant: unknown message types, unknown fields and lines that aren't JSON (Claude
/// Code prints a few warnings on stdout) become `.other`, so a newer CLI doesn't break a turn.
public enum ClaudeCodeEvent: Hashable, Sendable {
  /// `system/init`: the session is set up; the MCP servers' status is known.
  case started(ClaudeCodeSession)
  /// An assistant message: text, tool calls, thinking.
  case assistant([ClaudeCodeContent])
  /// Tool results fed back to the model (a `user` message).
  case toolResults([ClaudeCodeToolResult])
  /// `system/api_retry`: the API call failed and Claude Code is retrying.
  case retrying(attempt: Int?, error: String?)
  /// `result`: the turn is over.
  case finished(ClaudeCodeResult)
  /// Anything else, as `type` or `type/subtype` (or the raw line if it isn't JSON).
  case other(String)

  public init(line: String) {
    guard let data = line.data(using: .utf8),
      let envelope = try? JSONDecoder().decode(Envelope.self, from: data)
    else {
      self = .other(line)
      return
    }
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    switch (envelope.type, envelope.subtype) {
    case ("system", "init"):
      guard let setup = try? decoder.decode(InitLine.self, from: data) else { break }
      self = .started(ClaudeCodeSession(setup))
      return
    case ("system", "api_retry"):
      let retry = try? decoder.decode(RetryLine.self, from: data)
      self = .retrying(attempt: retry?.attempt, error: retry?.error)
      return
    case ("assistant", _):
      guard let message = try? decoder.decode(MessageLine.self, from: data) else { break }
      self = .assistant(message.message.content.compactMap(ClaudeCodeContent.init))
      return
    case ("user", _):
      guard let message = try? decoder.decode(MessageLine.self, from: data) else { break }
      let results = message.message.content.compactMap(ClaudeCodeToolResult.init)
      guard !results.isEmpty else { break }
      self = .toolResults(results)
      return
    case ("result", _):
      guard let result = try? decoder.decode(ResultLine.self, from: data) else { break }
      self = .finished(ClaudeCodeResult(result, structuredOutput: Self.structuredOutput(of: data)))
      return
    default:
      break
    }
    self = .other([envelope.type, envelope.subtype].compactMap(\.self).joined(separator: "/"))
  }

  /// `structured_output` re-encoded as JSON, whatever its shape.
  private static func structuredOutput(of line: Data) -> Data? {
    guard let object = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
      let output = object["structured_output"], !(output is NSNull)
    else { return nil }
    return try? JSONSerialization.data(withJSONObject: output, options: [.fragmentsAllowed])
  }
}

/// What `system/init` reports about the session.
public struct ClaudeCodeSession: Hashable, Sendable {
  public let id: String
  public let model: String?
  public let version: String?
  /// Every tool the model can call, e.g. `mcp__crampet__observe`.
  public let tools: [String]
  /// MCP server name → status (`connected`, `failed`, `needs-auth`, `pending`).
  public let mcpServers: [String: String]
  public let capabilities: [String]
  /// Loaded plugins by name; with Crampet's own config directory only Claude Code's built-in ones.
  public let plugins: [String]
  /// Where the API key came from (`ANTHROPIC_API_KEY`, `none`, …).
  public let apiKeySource: String?

  fileprivate init(_ line: InitLine) {
    id = line.sessionId
    model = line.model
    version = line.claudeCodeVersion
    tools = line.tools ?? []
    mcpServers = Dictionary(
      (line.mcpServers ?? []).map { ($0.name, $0.status) }, uniquingKeysWith: { $1 })
    capabilities = line.capabilities ?? []
    plugins = (line.plugins ?? []).map(\.name)
    apiKeySource = line.apiKeySource
  }

  /// Whether the MCP server `name` connected.
  public func isConnected(_ name: String) -> Bool { mcpServers[name] == "connected" }
}

public enum ClaudeCodeContent: Hashable, Sendable {
  case text(String)
  case thinking(String)
  /// A tool call; `input` is the arguments as JSON.
  case toolUse(id: String, name: String, input: String)

  fileprivate init?(_ block: ContentBlock) {
    switch block.type {
    case "text": self = .text(block.text ?? "")
    case "thinking": self = .thinking(block.thinking ?? "")
    case "tool_use":
      self = .toolUse(
        id: block.id ?? "", name: block.name ?? "", input: block.input?.json ?? "{}")
    default: return nil
    }
  }
}

public struct ClaudeCodeToolResult: Hashable, Sendable {
  public let toolUseID: String
  public let isError: Bool
  /// The result's text blocks, joined.
  public let text: String

  fileprivate init?(_ block: ContentBlock) {
    guard block.type == "tool_result", let id = block.toolUseId else { return nil }
    toolUseID = id
    isError = block.isError ?? false
    text = block.content?.text ?? ""
  }
}

/// The `result` line: outcome, cost and usage of the whole turn.
public struct ClaudeCodeResult: Hashable, Sendable {
  public struct Usage: Hashable, Sendable {
    public let inputTokens: Int
    public let outputTokens: Int
    public let cacheCreationInputTokens: Int
    public let cacheReadInputTokens: Int
  }

  public let sessionID: String
  /// e.g. `success`, `error_max_turns`, `error_max_budget_usd`, `error_during_execution`.
  public let subtype: String?
  public let isError: Bool
  /// The final answer's text, or the error message.
  public let text: String?
  /// The JSON answer when the turn had an output schema.
  public let structuredOutput: Data?
  public let costUSD: Double
  public let turns: Int
  public let duration: Duration
  public let usage: Usage
  /// Why the turn stopped, when Claude Code says (e.g. `api_error`).
  public let terminalReason: String?
  /// Tool calls Claude Code refused, e.g. a built-in tool the role isn't allowed.
  public let permissionDenials: Int

  fileprivate init(_ line: ResultLine, structuredOutput: Data?) {
    sessionID = line.sessionId
    subtype = line.subtype
    isError = line.isError ?? false
    text = line.result
    self.structuredOutput = structuredOutput
    costUSD = line.totalCostUsd ?? 0
    turns = line.numTurns ?? 0
    duration = .milliseconds(line.durationMs ?? 0)
    usage = Usage(
      inputTokens: line.usage?.inputTokens ?? 0, outputTokens: line.usage?.outputTokens ?? 0,
      cacheCreationInputTokens: line.usage?.cacheCreationInputTokens ?? 0,
      cacheReadInputTokens: line.usage?.cacheReadInputTokens ?? 0)
    terminalReason = line.terminalReason
    permissionDenials = line.permissionDenials?.count ?? 0
  }
}

// MARK: - Wire shapes (only the fields Crampet reads)

private struct Envelope: Decodable {
  let type: String
  let subtype: String?
}

private struct InitLine: Decodable {
  struct MCPServer: Decodable {
    let name: String
    let status: String
  }
  let sessionId: String
  let model: String?
  let claudeCodeVersion: String?
  let tools: [String]?
  let mcpServers: [MCPServer]?
  let capabilities: [String]?
  let plugins: [Plugin]?
  let apiKeySource: String?

  struct Plugin: Decodable {
    let name: String
  }
}

private struct RetryLine: Decodable {
  let attempt: Int?
  let error: String?
}

private struct MessageLine: Decodable {
  struct Message: Decodable {
    let content: [ContentBlock]

    init(from decoder: any Decoder) throws {
      let container = try decoder.container(keyedBy: CodingKeys.self)
      // A user message's content may be a plain string.
      content = (try? container.decode([ContentBlock].self, forKey: .content)) ?? []
    }

    enum CodingKeys: String, CodingKey { case content }
  }
  let message: Message
}

private struct ContentBlock: Decodable {
  let type: String
  let text: String?
  let thinking: String?
  let id: String?
  let name: String?
  let input: JSONValue?
  let toolUseId: String?
  let isError: Bool?
  let content: ToolResultContent?
}

/// A tool result's `content`: a string or a list of blocks.
private struct ToolResultContent: Decodable {
  let text: String

  init(from decoder: any Decoder) throws {
    let container = try decoder.singleValueContainer()
    if let string = try? container.decode(String.self) {
      text = string
    } else {
      struct Block: Decodable {
        let type: String
        let text: String?
      }
      let blocks = (try? container.decode([Block].self)) ?? []
      text = blocks.compactMap { $0.type == "text" ? $0.text : nil }.joined(separator: "\n")
    }
  }
}

private struct ResultLine: Decodable {
  struct Usage: Decodable {
    let inputTokens: Int?
    let outputTokens: Int?
    let cacheCreationInputTokens: Int?
    let cacheReadInputTokens: Int?
  }
  struct Denial: Decodable {}
  let subtype: String?
  let isError: Bool?
  let result: String?
  let sessionId: String
  let totalCostUsd: Double?
  let numTurns: Int?
  let durationMs: Int?
  let usage: Usage?
  let terminalReason: String?
  let permissionDenials: [Denial]?
}

/// Any JSON value, kept so a tool call's input can be re-encoded as text.
private struct JSONValue: Decodable {
  let json: String

  init(from decoder: any Decoder) throws {
    let value = try AnyJSON(from: decoder)
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
    json = String(decoding: try encoder.encode(value), as: UTF8.self)
  }
}

private enum AnyJSON: Codable {
  case null
  case bool(Bool)
  case number(Double)
  case string(String)
  case array([AnyJSON])
  case object([String: AnyJSON])

  init(from decoder: any Decoder) throws {
    let container = try decoder.singleValueContainer()
    if container.decodeNil() {
      self = .null
    } else if let bool = try? container.decode(Bool.self) {
      self = .bool(bool)
    } else if let number = try? container.decode(Double.self) {
      self = .number(number)
    } else if let string = try? container.decode(String.self) {
      self = .string(string)
    } else if let array = try? container.decode([AnyJSON].self) {
      self = .array(array)
    } else {
      self = .object(try container.decode([String: AnyJSON].self))
    }
  }

  func encode(to encoder: any Encoder) throws {
    var container = encoder.singleValueContainer()
    switch self {
    case .null: try container.encodeNil()
    case .bool(let bool): try container.encode(bool)
    case .number(let number):
      if number == number.rounded(), abs(number) < 1e15 {
        try container.encode(Int64(number))
      } else {
        try container.encode(number)
      }
    case .string(let string): try container.encode(string)
    case .array(let array): try container.encode(array)
    case .object(let object): try container.encode(object)
    }
  }
}
