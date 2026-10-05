import Foundation

// Decoding of stream-json lines into the public model. The wire shapes and the initialisers from
// them stay private to this file.

extension ClaudeCodeEvent {
  public init(line: String) {
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    guard let decoded = try? decoder.decode(StreamJSON.Line.self, from: Data(line.utf8)) else {
      self = .other(line)
      return
    }
    self = decoded.event
  }
}

extension ClaudeCodeEvent.Session {
  fileprivate init(_ line: StreamJSON.InitLine) {
    id = line.sessionId
    model = line.model.map(ClaudeModel.init(rawValue:))
    version = line.claudeCodeVersion
    tools = line.tools ?? []
    mcpServers = Dictionary(
      (line.mcpServers ?? []).map { ($0.name, MCPServerStatus(rawValue: $0.status)) },
      uniquingKeysWith: { $1 })
    capabilities = line.capabilities ?? []
    plugins = (line.plugins ?? []).map(\.name)
    apiKeySource = line.apiKeySource
  }
}

extension ClaudeCodeEvent.Content {
  fileprivate init?(_ block: StreamJSON.ContentBlock) {
    switch block {
    case .text(let text): self = .text(text)
    case .thinking(let thinking): self = .thinking(thinking)
    case .toolUse(let id, let name, let input): self = .toolUse(id: id, name: name, input: input)
    case .toolResult, .other: return nil
    }
  }
}

extension ClaudeCodeEvent.ToolResult {
  fileprivate init?(_ block: StreamJSON.ContentBlock) {
    guard case .toolResult(let toolUseID, let isError, let text) = block else { return nil }
    self.init(toolUseID: toolUseID, isError: isError, text: text)
  }
}

extension ClaudeCodeResult {
  fileprivate init(_ line: StreamJSON.ResultLine) {
    sessionID = line.sessionId
    subtype = line.subtype.map(Subtype.init(rawValue:))
    isError = line.isError ?? false
    text = line.result
    structuredOutput = line.structuredOutput?.jsonData
    costUSD = line.totalCostUsd ?? 0
    turns = line.numTurns ?? 0
    duration = .milliseconds(line.durationMs ?? 0)
    usage = Usage(
      inputTokens: line.usage?.inputTokens ?? 0, outputTokens: line.usage?.outputTokens ?? 0,
      cacheCreationInputTokens: line.usage?.cacheCreationInputTokens ?? 0,
      cacheReadInputTokens: line.usage?.cacheReadInputTokens ?? 0)
    terminalReason = line.terminalReason.map(TerminalReason.init(rawValue:))
    permissionDenials = line.permissionDenials?.count ?? 0
  }
}

/// The stream-json wire shapes, with only the fields Crampet reads.
private enum StreamJSON {
  /// A whole line, decoded in one pass: `type` and `subtype` pick the payload, which is decoded
  /// from the same JSON.
  struct Line: Decodable {
    let event: ClaudeCodeEvent

    private enum CodingKeys: String, CodingKey { case type, subtype }

    init(from decoder: any Decoder) throws {
      let container = try decoder.container(keyedBy: CodingKeys.self)
      let type = try container.decode(String.self, forKey: .type)
      let subtype = try? container.decodeIfPresent(String.self, forKey: .subtype)
      event =
        Self.event(type: type, subtype: subtype, from: decoder)
        ?? .other([type, subtype].compactMap(\.self).joined(separator: "/"))
    }

    /// The payload's event, or `nil` for a type Crampet doesn't use or a payload that doesn't
    /// decode.
    private static func event(type: String, subtype: String?, from decoder: any Decoder)
      -> ClaudeCodeEvent?
    {
      switch (type, subtype) {
      case ("system", "init"):
        guard let line = try? InitLine(from: decoder) else { return nil }
        return .started(ClaudeCodeEvent.Session(line))
      case ("system", "api_retry"):
        let retry = try? RetryLine(from: decoder)
        return .retrying(attempt: retry?.attempt, error: retry?.error)
      case ("assistant", _):
        guard let line = try? MessageLine(from: decoder) else { return nil }
        return .assistant(line.message.content.compactMap(ClaudeCodeEvent.Content.init))
      case ("user", _):
        guard let line = try? MessageLine(from: decoder) else { return nil }
        let results = line.message.content.compactMap(ClaudeCodeEvent.ToolResult.init)
        return results.isEmpty ? nil : .toolResults(results)
      case ("result", _):
        guard let line = try? ResultLine(from: decoder) else { return nil }
        return .finished(ClaudeCodeResult(line))
      default:
        return nil
      }
    }
  }

  struct InitLine: Decodable {
    struct MCPServer: Decodable {
      let name: String
      let status: String
    }
    struct Plugin: Decodable {
      let name: String
    }
    let sessionId: String
    let model: String?
    let claudeCodeVersion: String?
    let tools: [String]?
    let mcpServers: [MCPServer]?
    let capabilities: [String]?
    let plugins: [Plugin]?
    let apiKeySource: String?
  }

  struct RetryLine: Decodable {
    let attempt: Int?
    let error: String?
  }

  struct MessageLine: Decodable {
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

  /// A block of a message's `content`.
  enum ContentBlock: Decodable {
    case text(String)
    case thinking(String)
    case toolUse(id: String, name: String, input: JSONValue)
    case toolResult(toolUseID: String, isError: Bool, text: String)
    /// A type Crampet doesn't use, or a block missing a field it needs.
    case other

    private enum CodingKeys: String, CodingKey {
      case type, text, thinking, id, name, input, toolUseId, isError, content
    }

    init(from decoder: any Decoder) throws {
      let container = try decoder.container(keyedBy: CodingKeys.self)
      func value<T: Decodable>(_ key: CodingKeys, as _: T.Type = T.self) -> T? {
        try? container.decodeIfPresent(T.self, forKey: key)
      }
      switch value(.type, as: String.self) {
      case "text":
        self = value(.text).map(Self.text) ?? .other
      case "thinking":
        self = value(.thinking).map(Self.thinking) ?? .other
      case "tool_use":
        guard let id: String = value(.id), let name: String = value(.name) else {
          self = .other
          return
        }
        self = .toolUse(id: id, name: name, input: value(.input) ?? .object([:]))
      case "tool_result":
        guard let toolUseID: String = value(.toolUseId) else {
          self = .other
          return
        }
        self = .toolResult(
          toolUseID: toolUseID, isError: value(.isError) ?? false,
          text: value(.content, as: ToolResultContent.self)?.text ?? "")
      default:
        self = .other
      }
    }
  }

  /// A tool result's `content`: a string or a list of blocks.
  struct ToolResultContent: Decodable {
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

  struct ResultLine: Decodable {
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
    let structuredOutput: JSONValue?
  }
}
