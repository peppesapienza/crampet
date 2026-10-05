import CrampetAgentTools
import CrampetAgents
import CrampetDevice
import CrampetDeviceIOS
import CrampetDriver
import CrampetPrimitives
import CrampetProcesses
import Foundation
import Synchronization

/// One Operator turn on a freshly launched app, and what it did.
struct OperatorRun {
  let number: Int
  let client: DriverClient
  let backend: ClaudeCodeCLI
  let model: String
  let output: URL

  func run() async throws -> RunResult {
    let session = DeviceSession(
      appID: AgentLoopSpike.appID, driver: XCUITestUIDriver(client: client))
    let tools = DeviceTools(session: session)
    let server = AgentToolServer()
    let endpoint = try await server.openSession(try tools.tools())

    let turn = ClaudeCodeCLI.Turn(
      prompt: AgentLoopSpike.task, model: ClaudeModel(rawValue: model),
      systemPrompt: .replacing(try AgentRole.operator.systemPrompt()),
      mcpServer: .init(url: endpoint.url, token: endpoint.token), maxBudgetUSD: 2, maxTurns: 40,
      workingDirectory: output.appending(path: "work/run-\(number)", directoryHint: .isDirectory))

    let events = Mutex<[ClaudeCodeEvent]>([])
    let clock = ContinuousClock()
    let start = clock.now
    var result = RunResult(number: number)
    do {
      result.claude = try await backend.run(turn) { event in
        events.withLock { $0.append(event) }
      }
    } catch {
      result.error = "\(error)"
    }
    result.wallClock = clock.now - start
    result.events = events.withLock { $0 }
    result.finishSummary = tools.finishSummary
    await server.stop()

    // Judge by the app, not by what the agent says: Settings shows "Sign out".
    let final = try await session.observe()
    result.reachedSettings = final.root.preOrder.contains { $0.identifier == "settings.signOut" }
    result.finalScreen = final.agentView().description
    if let png = try? await client.send(.screenshot).png {
      try? png.write(to: output.appending(path: "run-\(number).png"))
    }
    try result.log.write(
      to: output.appending(path: "run-\(number).events.txt"), atomically: true, encoding: .utf8)
    return result
  }
}

struct RunResult {
  let number: Int
  var claude: ClaudeCodeResult?
  var error: String?
  var events: [ClaudeCodeEvent] = []
  var wallClock: Duration = .zero
  var finishSummary: String?
  var reachedSettings = false
  var finalScreen = ""

  var passed: Bool { reachedSettings && finishSummary != nil }

  /// The model id Claude Code resolved `--model` to, as `system/init` reported it.
  var resolvedModel: String? {
    events.lazy.compactMap { event -> String? in
      guard case .started(let session) = event else { return nil }
      return session.model?.rawValue
    }.first
  }

  /// Tool names called, in order, without the `mcp__crampet__` prefix.
  var toolCalls: [String] {
    events.flatMap { event -> [String] in
      guard case .assistant(let content) = event else { return [] }
      return content.compactMap {
        if case .toolUse(_, let name, _) = $0 {
          name.replacingOccurrences(of: "mcp__crampet__", with: "")
        } else {
          nil
        }
      }
    }
  }

  /// Error results the tools returned, shortened.
  var toolErrors: [String] {
    events.flatMap { event -> [String] in
      guard case .toolResults(let results) = event else { return [] }
      return results.filter(\.isError).map { String($0.text.prefix(160)) }
    }
  }

  var oneLine: String {
    let outcome = passed ? "✔" : "✘"
    guard let claude else { return "\(outcome) no result: \(error ?? "?")" }
    return
      "\(outcome) \(resolvedModel ?? "?") · \(claude.turns) turns · \(toolCalls.count) tool calls (\(toolErrors.count) errors) · "
      + "$\(String(format: "%.4f", claude.costUSD)) · \(wallClock.seconds) · "
      + "settings \(reachedSettings ? "reached" : "not reached")"
  }

  var log: String {
    (events.map { "\($0)" } + [
      "", "finish: \(finishSummary ?? "never called")", "error: \(error ?? "none")", "",
      "final screen:", finalScreen,
    ]).joined(separator: "\n")
  }

  static func report(_ runs: [RunResult], model: String, task: String) -> String {
    var lines = [
      "# Spike S5 report", "",
      "Model `\(model)` (ran as \(Set(runs.compactMap(\.resolvedModel)).sorted().map { "`\($0)`" }.joined(separator: ", "))) · \(runs.count) runs · \(Date.now.formatted())",
      "",
      "Task: \(task)", "",
      "| Run | Pass | Turns | Tool calls | Tool errors | $ | Wall-clock | In | Cache write | Cache read | Out |",
      "|---|---|---|---|---|---|---|---|---|---|---|",
    ]
    for run in runs {
      let usage = run.claude?.usage
      lines.append(
        "| \(run.number) | \(run.passed ? "✅" : "❌") | \(run.claude?.turns ?? 0) | "
          + "\(run.toolCalls.count) | \(run.toolErrors.count) | "
          + "\(String(format: "%.4f", run.claude?.costUSD ?? 0)) | \(run.wallClock.seconds) | "
          + "\(usage?.inputTokens ?? 0) | \(usage?.cacheCreationInputTokens ?? 0) | "
          + "\(usage?.cacheReadInputTokens ?? 0) | \(usage?.outputTokens ?? 0) |")
    }
    let passed = runs.filter(\.passed)
    lines += [
      "",
      "**\(passed.count)/\(runs.count) passed.** Median of the passing runs: "
        + "\(median(passed.compactMap { $0.claude?.turns })) turns, "
        + "$\(String(format: "%.4f", median(passed.compactMap { $0.claude?.costUSD }))), "
        + "\(String(format: "%.1f", median(passed.map(\.wallClock.secondsValue)))) s.", "",
    ]
    for run in runs {
      lines += [
        "## Run \(run.number) \(run.passed ? "✅" : "❌")", "",
        "- Tool calls: \(run.toolCalls.joined(separator: " → "))",
        "- finish: \(run.finishSummary ?? "never called")",
        "- Result: \(run.claude.map { "\($0.subtype?.rawValue ?? "?"), isError \($0.isError)" } ?? "none")"
          + (run.error.map { " · error: \($0)" } ?? ""),
      ]
      lines += run.toolErrors.map {
        "- Tool error: \($0.replacingOccurrences(of: "\n", with: " "))"
      }
      lines.append("")
    }
    return lines.joined(separator: "\n")
  }
}

func median<T: Comparable & Numeric>(_ values: [T]) -> T {
  guard !values.isEmpty else { return 0 }
  return values.sorted()[values.count / 2]
}

extension Duration {
  var secondsValue: Double {
    let (seconds, attoseconds) = components
    return Double(seconds) + Double(attoseconds) / 1e18
  }

  var seconds: String { String(format: "%.1f s", secondsValue) }
}
