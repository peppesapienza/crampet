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
    let answer = try await backend.structuredAnswer(
      of: .planner, named: "The Planner", prompt: request.prompt, model: model,
      maxBudgetUSD: maxBudgetUSD, scratchDirectory: scratchDirectory,
      malformed: CrampetError.malformed)
    return try Answer(decoding: answer).plan(for: request)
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

// MARK: - The prompt

extension PlanRequest {
  /// The role's input (docs/06-agents.md §1): the intent, the project's flows and names, and, in
  /// a revision, the plan sent back with the person's feedback. Everything the person or the
  /// project wrote sits in a tag, as data.
  var prompt: String {
    var sections = [
      [intent].section("intent"),
      flows.map { "\($0.id): \($0.name) — \($0.intent)" }.section("flows"),
      vars.section("vars"),
      secrets.section("secrets"),
    ]
    if let revision {
      sections += [
        [revision.plan.promptText].section("previous_plan"),
        [revision.feedback].section("feedback"),
        "Revise the previous plan as the feedback asks.",
      ]
    }
    return sections.joined(separator: "\n")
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
