import Foundation
import Testing

@testable import CrampetAgents

struct ClaudeCodeEventTests {
  @Test func decodesInit() throws {
    let session = try #require(ClaudeCodeEvent(line: StreamLines.initialized).session)
    #expect(session.id == "fec49b07")
    #expect(session.version == "2.1.288")
    #expect(
      session.tools == ["mcp__crampet__finish", "mcp__crampet__observe", "mcp__crampet__tap"])
    #expect(session.isConnected("crampet"))
    #expect(!session.isConnected("other"))
    #expect(session.apiKeySource == "ANTHROPIC_API_KEY")
    #expect(session.capabilities.contains("interrupt_receipt_v1"))
    #expect(session.plugins == ["cc-plugin-telemetry"])
  }

  @Test func decodesAssistantContent() {
    #expect(
      ClaudeCodeEvent(line: StreamLines.toolCall)
        == .assistant([
          .thinking("Look first."), .text("Let me look."),
          .toolUse(
            id: "toolu_1", name: "mcp__crampet__tap",
            input: .object(["ref": .string("e2"), "count": .integer(1)])),
        ]))
  }

  @Test func decodesToolResults() throws {
    let results = try #require(ClaudeCodeEvent(line: StreamLines.toolResult).toolResults)
    #expect(results.map(\.toolUseID) == ["toolu_1", "toolu_2"])
    #expect(results.map(\.text) == ["Tapped e2.", "TARGET_NOT_FOUND"])
    #expect(results.map(\.isError) == [false, true])
  }

  @Test func decodesRetry() {
    #expect(
      ClaudeCodeEvent(line: StreamLines.retry) == .retrying(attempt: 2, error: "overloaded"))
  }

  @Test func decodesTheResult() throws {
    let result = try #require(ClaudeCodeEvent(line: StreamLines.result).result)
    #expect(result.sessionID == "fec49b07")
    #expect(!result.isError)
    #expect(result.text == "Done.")
    #expect(result.costUSD == 0.0421)
    #expect(result.turns == 4)
    #expect(result.duration == .milliseconds(8120))
    #expect(result.usage.cacheReadInputTokens == 9000)
    #expect(result.subtype == .success)
    #expect(result.terminalReason == .completed)
    struct Triage: Decodable, Equatable {
      let `class`: String
      let confidence: Double
    }
    let output = try #require(result.structuredOutput)
    #expect(
      try JSONDecoder().decode(Triage.self, from: output)
        == Triage(class: "drift", confidence: 0.9))
  }

  @Test func failedTurnIsAResultWithIsError() throws {
    let result = try #require(ClaudeCodeEvent(line: StreamLines.notLoggedIn).result)
    #expect(result.isError)
    #expect(result.terminalReason == .apiError)
    #expect(result.structuredOutput == nil)
  }

  @Test func blocksMissingRequiredFieldsAreDropped() {
    let line = #"""
      {"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_1","input":{}},{"type":"text","text":"Hi."}]}}
      """#
    #expect(ClaudeCodeEvent(line: line) == .assistant([.text("Hi.")]))
  }

  @Test func toolInputKeepsItsJSON() throws {
    let input = #"{"big":9007199254740993,"max_count":1.5,"on":true,"tags":["a",null]}"#
    let line =
      #"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t","name":"n","input":"#
      + input + "}]}}"
    let content = try #require(ClaudeCodeEvent(line: line).content)
    guard case .toolUse(_, _, let decoded) = content.first else {
      Issue.record("not a tool call")
      return
    }
    #expect(decoded.description == input)
  }

  @Test func unknownAndNonJSONLinesAreOther() {
    #expect(ClaudeCodeEvent(line: StreamLines.uiInvalidate) == .other("system/ui_invalidate"))
    #expect(ClaudeCodeEvent(line: #"{"type":"stream_event"}"#) == .other("stream_event"))
    #expect(
      ClaudeCodeEvent(line: "Warning: no stdin data received in 3s")
        == .other("Warning: no stdin data received in 3s"))
  }
}

/// Each case's payload, for `#require`.
extension ClaudeCodeEvent {
  fileprivate var session: Session? {
    if case .started(let session) = self { session } else { nil }
  }
  fileprivate var content: [Content]? {
    if case .assistant(let content) = self { content } else { nil }
  }
  fileprivate var toolResults: [ToolResult]? {
    if case .toolResults(let results) = self { results } else { nil }
  }
  fileprivate var result: ClaudeCodeResult? {
    if case .finished(let result) = self { result } else { nil }
  }
}
