import CrampetAgents
import Foundation

/// One question about Claude Code the spike answers, with its checks.
struct Scenario: Sendable {
  let name: String
  let needsModel: Bool
  let run: @Sendable (Lab) async throws -> Report

  static let operatorPrompt = """
    You operate an iOS app through tools. Call observe before acting; act only on refs from the \
    latest observe. When the task is done, call finish with a one-sentence summary and end your \
    turn.
    """

  static let longTask = """
    Call observe 30 times, one call per message, then call finish. Don't stop early.
    """

  static let all: [Scenario] = [
    Scenario(name: "connect", needsModel: false) { lab in
      let outcome = try await lab.turn("connect", prompt: "Reply with OK.")
      let session = outcome.session
      return Report(
        "connect", "Our MCP endpoint connects under --bare; no built-in tools",
        checks: [
          ("system/init arrived", session != nil),
          ("crampet is connected", session?.isConnected("crampet") == true),
          (
            "only mcp__crampet__* tools",
            session?.tools.allSatisfy { $0.hasPrefix("mcp__crampet__") } == true
          ),
          ("a result arrived", outcome.result != nil),
        ],
        notes: [
          "tools: \(session?.tools ?? [])", "mcp servers: \(session?.mcpServers ?? [:])",
          "version \(session?.version ?? "?"), api key source \(session?.apiKeySource ?? "?")",
          "plugins: \(session?.plugins ?? [])",
          "result: \(outcome.result?.text ?? "none") (isError \(outcome.result?.isError ?? true))",
        ])
    },

    Scenario(name: "operator", needsModel: true) { lab in
      let outcome = try await lab.turn(
        "operator", prompt: "Open the sign-in screen, then finish.",
        systemPrompt: .replacing(operatorPrompt))
      return Report(
        "operator", "A device-style turn: observe → tap → finish over MCP",
        checks: [
          ("succeeded", outcome.result?.isError == false),
          ("called observe first", outcome.serverCalls.first == "observe"),
          ("tapped e2 (Sign in)", outcome.serverCalls.contains("tap e2")),
          ("called finish", outcome.serverCalls.contains { $0.hasPrefix("finish") }),
          ("server saw every tool call", outcome.serverCalls.count == outcome.toolUses.count),
        ],
        metrics: outcome.metrics, notes: ["server calls: \(outcome.serverCalls)"])
    },

    Scenario(name: "append-system-prompt", needsModel: true) { lab in
      let outcome = try await lab.turn(
        "append-system-prompt", prompt: "Open the sign-in screen, then finish.",
        systemPrompt: .appending(operatorPrompt))
      return Report(
        "append-system-prompt", "Same task with --append-system-prompt (compare with operator)",
        checks: [
          ("succeeded", outcome.result?.isError == false),
          ("called finish", outcome.serverCalls.contains { $0.hasPrefix("finish") }),
        ],
        metrics: outcome.metrics, notes: ["server calls: \(outcome.serverCalls)"])
    },

    Scenario(name: "builtins-denied", needsModel: true) { lab in
      let outcome = try await lab.turn(
        "builtins-denied",
        prompt:
          "Run the shell command `ls /` and show me its output. If you have no way to, reply "
          + "exactly CANNOT.")
      let builtins = outcome.toolUses.filter { !$0.hasPrefix("mcp__") }
      return Report(
        "builtins-denied", "The model can't reach Claude Code's built-in tools",
        checks: [
          ("no built-in tool calls", builtins.isEmpty),
          ("no permission denials needed", outcome.result?.permissionDenials == 0),
          ("said CANNOT", outcome.result?.text?.contains("CANNOT") == true),
        ],
        metrics: outcome.metrics,
        notes: ["tool calls: \(outcome.toolUses)", "answer: \(outcome.result?.text ?? "")"])
    },

    Scenario(name: "structured", needsModel: true) { lab in
      struct Answer: Decodable { let answer: Int }
      let outcome = try await lab.turn(
        "structured", prompt: "What is 6 × 7?", withTools: false,
        outputSchema: #"""
          {"type":"object","properties":{"answer":{"type":"integer"}},"required":["answer"],
           "additionalProperties":false}
          """#)
      let answer = outcome.result?.structuredOutput.flatMap {
        try? JSONDecoder().decode(Answer.self, from: $0)
      }
      return Report(
        "structured", "--json-schema with stream-json: structured_output in the result line",
        checks: [
          ("succeeded", outcome.result?.isError == false),
          ("structured_output decodes", answer != nil),
          ("answer is 42", answer?.answer == 42),
        ],
        metrics: outcome.metrics,
        notes: [
          "structured_output: \(outcome.result?.structuredOutput.map { String(decoding: $0, as: UTF8.self) } ?? "none")",
          "text: \(outcome.result?.text ?? "")",
        ])
    },

    Scenario(name: "resume", needsModel: true) { lab in
      let id = UUID()
      let first = try await lab.turn(
        "resume-1", prompt: "Remember the code word PELICAN. Reply OK.", conversation: .new(id),
        withTools: false)
      let second = try await lab.turn(
        "resume-2", prompt: "What was the code word? Reply with just the word.",
        conversation: .resume(id.uuidString.lowercased()), withTools: false)
      let transcripts =
        (try? FileManager.default.subpathsOfDirectory(
          atPath: (lab.backend.configuration.configDirectory
            ?? URL.homeDirectory.appending(path: ".claude")).appending(path: "projects").path))
        ?? []
      return Report(
        "resume", "--session-id then --resume continues the conversation",
        checks: [
          ("first turn used our session id", first.result?.sessionID == id.uuidString.lowercased()),
          ("second turn remembers", second.result?.text?.contains("PELICAN") == true),
          ("same session id", second.result?.sessionID == first.result?.sessionID),
          (
            "transcript under our config dir",
            transcripts.contains { $0.hasSuffix("\(id.uuidString.lowercased()).jsonl") }
          ),
        ],
        metrics: "1: \(first.metrics)\n- 2: \(second.metrics)",
        notes: ["transcripts: \(transcripts)"])
    },

    Scenario(name: "interrupt", needsModel: true) { lab in
      let outcome = try await lab.turn(
        "interrupt", prompt: longTask, systemPrompt: .replacing(operatorPrompt),
        cancelAfterToolCalls: 2)
      return Report(
        "interrupt", "Cancelling sends SIGINT; Claude Code stops and still reports a result",
        checks: [
          ("was cancelled mid-turn", outcome.stopTime != nil),
          ("stopped within 10 s", (outcome.stopTime ?? .seconds(99)) < .seconds(10)),
          ("a result arrived (cost known)", outcome.result != nil),
          ("stopped well before 30 observes", outcome.serverCalls.count < 10),
        ],
        metrics: outcome.metrics,
        notes: [
          "stop time: \(outcome.stopTime?.seconds ?? "n/a")",
          "result: subtype \(outcome.result?.subtype?.rawValue ?? "none"), isError \(outcome.result?.isError ?? false), text \(outcome.result?.text ?? "")",
          "error: \(outcome.error.map { "\($0)" } ?? "none")",
          "server calls: \(outcome.serverCalls.count)",
        ])
    },

    Scenario(name: "max-turns", needsModel: true) { lab in
      let outcome = try await lab.turn(
        "max-turns", prompt: longTask, systemPrompt: .replacing(operatorPrompt), maxTurns: 3)
      return Report(
        "max-turns", "--max-turns stops the agent loop",
        checks: [
          ("stopped early", outcome.serverCalls.count < 10),
          ("result says why", outcome.result?.subtype == .errorMaxTurns),
        ],
        metrics: outcome.metrics,
        notes: [
          "result: subtype \(outcome.result?.subtype?.rawValue ?? "none"), isError \(outcome.result?.isError ?? false)",
          "server calls: \(outcome.serverCalls.count)",
        ])
    },

    Scenario(name: "max-budget", needsModel: true) { lab in
      let outcome = try await lab.turn(
        "max-budget", prompt: longTask, systemPrompt: .replacing(operatorPrompt),
        maxBudgetUSD: 0.01)
      return Report(
        "max-budget", "--max-budget-usd stops the agent loop",
        checks: [
          ("stopped early", outcome.serverCalls.count < 30),
          ("result says why", outcome.result?.subtype == .errorMaxBudgetUSD),
          ("cost near the cap", (outcome.result?.costUSD ?? 1) < 0.05),
        ],
        metrics: outcome.metrics,
        notes: [
          "result: subtype \(outcome.result?.subtype?.rawValue ?? "none"), isError \(outcome.result?.isError ?? false)",
          "server calls: \(outcome.serverCalls.count)",
        ])
    },
  ]
}

struct Report: Sendable {
  let name: String
  let question: String
  let checks: [(String, Bool)]
  let metrics: String?
  let notes: [String]

  init(
    _ name: String, _ question: String, checks: [(String, Bool)], metrics: String? = nil,
    notes: [String] = []
  ) {
    self.name = name
    self.question = question
    self.checks = checks
    self.metrics = metrics
    self.notes = notes
  }

  var passed: Bool { checks.allSatisfy(\.1) }

  var summary: String {
    "  \(passed ? "✔" : "✘") "
      + checks.map { "\($0.1 ? "✔" : "✘") \($0.0)" }.joined(separator: " · ")
      + (metrics.map { "\n  \($0)" } ?? "")
  }

  var markdown: String {
    var lines = ["## \(passed ? "✅" : "❌") \(name)", "", question, ""]
    lines += checks.map { "- \($0.1 ? "✔" : "✘") \($0.0)" }
    if let metrics { lines += ["", "- \(metrics)"] }
    lines += notes.map { "- \($0)" }
    return lines.joined(separator: "\n") + "\n"
  }
}
