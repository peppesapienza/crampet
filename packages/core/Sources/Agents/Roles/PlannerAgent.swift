import CrampetAuthoring
import CrampetFlows
import CrampetPrimitives
import Foundation

/// The Planner role on an agent backend: one structured turn, no tools (docs/06-agents.md §1).
public struct PlannerAgent: Planner {
  let backend: any AgentBackend
  let model: ClaudeModel
  let scratchDirectory: URL
  let maxBudgetUSD: Double?

  /// - Parameters:
  ///   - scratchDirectory: Holds the Planner's working directory, always the same one so Claude
  ///     Code's transcripts of its calls land in one folder instead of one per call.
  ///   - maxBudgetUSD: Claude Code's spending cap for the call; a single-call role has no budget
  ///     of its own (D38), so none by default.
  public init(
    backend: some AgentBackend, model: ClaudeModel = AgentRole.planner.defaultModel,
    scratchDirectory: URL, maxBudgetUSD: Double? = nil
  ) {
    self.backend = backend
    self.model = model
    self.scratchDirectory = scratchDirectory
    self.maxBudgetUSD = maxBudgetUSD
  }

  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when the turn fails (a bad key, no `claude`),
  ///   `BUDGET_EXCEEDED` when Claude Code's caps stop it, `AGENT_OUTPUT_INVALID` when the answer isn't a
  ///   plan the project can use, and `CancellationError` when cancelled.
  public func plan(_ request: PlanRequest) async throws -> Plan {
    let turn = ClaudeCodeCLI.Turn(
      prompt: request.prompt,
      model: model,
      systemPrompt: .replacing(try AgentRole.planner.systemPrompt()),
      outputSchema: try AgentRole.planner.outputSchema(),
      maxBudgetUSD: maxBudgetUSD,
      workingDirectory: scratchDirectory.appending(path: "planner", directoryHint: .isDirectory))
    let result = try await backend.run(turn, onEvent: { _ in })
    // A cancelled turn still reports a result, which isn't an answer.
    try Task.checkCancellation()
    return try Answer(decoding: result.structuredAnswer()).plan(for: request)
  }
}

// MARK: - The answer

extension PlannerAgent {
  /// The structured answer, as `planner.schema.json` describes it.
  private struct Answer: Decodable {
    let intents: [String]
    let reusedFlows: [FlowID]
    let vars: [String]
    let secrets: [String]
    let openQuestions: [String]

    init(decoding output: Data) throws {
      do {
        self = try JSONDecoder().decode(Self.self, from: output)
      } catch {
        throw CrampetError.malformed("\(error)")
      }
    }

    /// The `Plan`, refused when it breaks `Plan`'s invariants or uses what the request lacks. The
    /// questions the person already answered in the plan being revised stay answered.
    func plan(for request: PlanRequest) throws -> Plan {
      let answered = request.revision?.plan.openQuestions.filter { $0.answer != nil } ?? []
      let asked = openQuestions.map(\.trimmed).filter { text in
        !answered.contains { $0.text == text }
      }
      do {
        let plan = try Plan(
          intents: intents.map(\.trimmed), reusedFlows: reusedFlows, vars: vars,
          secrets: secrets, openQuestions: answered + asked.map { Plan.Question($0) })
        try plan.check(against: request)
        return plan
      } catch let error as CrampetError {
        throw CrampetError.malformed(error.message)
      }
    }
  }
}

extension ClaudeCodeResult {
  /// The JSON answer of a turn that succeeded.
  fileprivate func structuredAnswer() throws -> Data {
    if let subtype, subtype == .errorMaxBudgetUSD || subtype == .errorMaxTurns {
      throw CrampetError(
        code: .budgetExceeded, message: "The Planner stopped before it answered (\(subtype))")
    }
    guard !isError else {
      throw CrampetError(
        code: .agentBackendUnavailable,
        message: "The Planner's turn failed: \(text ?? "no reason given")",
        hint: "Check the agent sign-in in Settings, or run `crampet doctor`")
    }
    guard let structuredOutput else {
      throw CrampetError.malformed("It answered without the structured plan.")
    }
    return structuredOutput
  }
}

// MARK: - The prompt

extension PlanRequest {
  /// The role's input (docs/06-agents.md §1): the intent, the project's flows and names, and, in
  /// a revision, the plan sent back with the person's feedback. Everything the person or the
  /// project wrote sits in a tag, as data.
  var prompt: String {
    var sections = [
      Self.section("intent", [intent]),
      Self.section("flows", flows.map { "\($0.id): \($0.name) — \($0.intent)" }),
      Self.section("vars", vars),
      Self.section("secrets", secrets),
    ]
    if let revision {
      sections += [
        Self.section("previous_plan", [revision.plan.promptText]),
        Self.section("feedback", [revision.feedback]),
        "Revise the previous plan as the feedback asks.",
      ]
    }
    return sections.joined(separator: "\n")
  }

  private static func section(_ tag: String, _ lines: [String]) -> String {
    "<\(tag)>\n\(lines.isEmpty ? "(none)" : lines.joined(separator: "\n"))\n</\(tag)>"
  }
}

extension Plan {
  /// The plan as the Planner reads it back when it revises it.
  fileprivate var promptText: String {
    let reused =
      reusedFlows.isEmpty ? "(none)" : reusedFlows.map(\.rawValue).joined(separator: ", ")
    var lines = ["Reused flows: \(reused)", "Steps:"]
    lines += intents.enumerated().map { "\($0.offset + 1). \($0.element)" }
    if !vars.isEmpty { lines.append("Variables: \(vars.joined(separator: ", "))") }
    if !secrets.isEmpty { lines.append("Secrets: \(secrets.joined(separator: ", "))") }
    for question in openQuestions {
      lines.append(
        "Question: \(question.text) — \(question.answer.map { "answered: \($0)" } ?? "unanswered")")
    }
    return lines.joined(separator: "\n")
  }
}

extension CrampetError {
  fileprivate static func malformed(_ detail: String) -> CrampetError {
    CrampetError(
      code: .agentOutputInvalid, message: "The Planner's answer isn't a usable plan: \(detail)",
      hint: "Try again, or reword the intent")
  }
}

extension String {
  fileprivate var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}
