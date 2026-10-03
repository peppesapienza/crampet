import Foundation
import Testing

@testable import CrampetAgents

/// Stream-json lines as Claude Code 2.1.288 prints them (trimmed of fields Crampet ignores).
enum StreamLines {
  static let initialized = #"""
    {"type":"system","subtype":"init","cwd":"/tmp/s","session_id":"fec49b07","tools":["mcp__crampet__finish","mcp__crampet__observe","mcp__crampet__tap"],"mcp_servers":[{"name":"crampet","status":"connected","source":"dynamic"}],"model":"claude-opus-5","permissionMode":"dontAsk","apiKeySource":"ANTHROPIC_API_KEY","claude_code_version":"2.1.288","capabilities":["interrupt_receipt_v1","msg_lifecycle_v1"],"plugins":[{"name":"cc-plugin-telemetry","path":"builtin","source":"cc-plugin-telemetry@builtin"}],"uuid":"6c6197ef"}
    """#
  static let toolCall = #"""
    {"type":"assistant","message":{"id":"m1","role":"assistant","model":"claude-opus-5","content":[{"type":"thinking","thinking":"Look first."},{"type":"text","text":"Let me look."},{"type":"tool_use","id":"toolu_1","name":"mcp__crampet__tap","input":{"ref":"e2","count":1}}]},"session_id":"fec49b07"}
    """#
  static let toolResult = #"""
    {"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":[{"type":"text","text":"Tapped e2."}]},{"type":"tool_result","tool_use_id":"toolu_2","is_error":true,"content":"TARGET_NOT_FOUND"}]},"session_id":"fec49b07"}
    """#
  static let retry = #"""
    {"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":1200,"error_status":529,"error":"overloaded","session_id":"fec49b07"}
    """#
  static let result = #"""
    {"type":"result","subtype":"success","is_error":false,"duration_ms":8120,"num_turns":4,"result":"Done.","session_id":"fec49b07","total_cost_usd":0.0421,"usage":{"input_tokens":12,"cache_creation_input_tokens":4100,"cache_read_input_tokens":9000,"output_tokens":310},"permission_denials":[],"terminal_reason":"completed","structured_output":{"class":"drift","confidence":0.9}}
    """#
  static let notLoggedIn = #"""
    {"duration_api_ms":0,"stop_reason":"stop_sequence","session_id":"fec49b07","total_cost_usd":0,"usage":{"input_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":0},"permission_denials":[],"terminal_reason":"api_error","is_error":true,"num_turns":1,"subtype":"success","result":"Not logged in · Please run /login","type":"result","duration_ms":46}
    """#
  static let uiInvalidate = #"""
    {"type":"system","subtype":"ui_invalidate","event":"ui.render","session_id":"fec49b07"}
    """#
}

struct ClaudeCodeEventTests {
  @Test func decodesInit() throws {
    guard case .started(let session) = ClaudeCodeEvent(line: StreamLines.initialized) else {
      Issue.record("not .started")
      return
    }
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
          .toolUse(id: "toolu_1", name: "mcp__crampet__tap", input: #"{"count":1,"ref":"e2"}"#),
        ]))
  }

  @Test func decodesToolResults() {
    guard case .toolResults(let results) = ClaudeCodeEvent(line: StreamLines.toolResult) else {
      Issue.record("not .toolResults")
      return
    }
    #expect(results.map(\.toolUseID) == ["toolu_1", "toolu_2"])
    #expect(results.map(\.text) == ["Tapped e2.", "TARGET_NOT_FOUND"])
    #expect(results.map(\.isError) == [false, true])
  }

  @Test func decodesRetry() {
    #expect(
      ClaudeCodeEvent(line: StreamLines.retry) == .retrying(attempt: 2, error: "overloaded"))
  }

  @Test func decodesTheResult() throws {
    guard case .finished(let result) = ClaudeCodeEvent(line: StreamLines.result) else {
      Issue.record("not .finished")
      return
    }
    #expect(result.sessionID == "fec49b07")
    #expect(!result.isError)
    #expect(result.text == "Done.")
    #expect(result.costUSD == 0.0421)
    #expect(result.turns == 4)
    #expect(result.duration == .milliseconds(8120))
    #expect(result.usage.cacheReadInputTokens == 9000)
    #expect(result.terminalReason == "completed")
    struct Triage: Decodable, Equatable {
      let `class`: String
      let confidence: Double
    }
    let output = try #require(result.structuredOutput)
    #expect(
      try JSONDecoder().decode(Triage.self, from: output)
        == Triage(class: "drift", confidence: 0.9))
  }

  @Test func failedTurnIsAResultWithIsError() {
    guard case .finished(let result) = ClaudeCodeEvent(line: StreamLines.notLoggedIn) else {
      Issue.record("not .finished")
      return
    }
    #expect(result.isError)
    #expect(result.terminalReason == "api_error")
    #expect(result.structuredOutput == nil)
  }

  @Test func unknownAndNonJSONLinesAreOther() {
    #expect(ClaudeCodeEvent(line: StreamLines.uiInvalidate) == .other("system/ui_invalidate"))
    #expect(ClaudeCodeEvent(line: #"{"type":"stream_event"}"#) == .other("stream_event"))
    #expect(
      ClaudeCodeEvent(line: "Warning: no stdin data received in 3s")
        == .other("Warning: no stdin data received in 3s"))
  }
}
