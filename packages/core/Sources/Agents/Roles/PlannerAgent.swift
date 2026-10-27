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
  ///   - scratchDirectory: Where each call makes its empty working directory, removed afterwards.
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
  ///   `BUDGET_EXCEEDED` when Claude Code's caps stop it, `INVALID_ARGS` when the answer isn't a
  ///   plan the project can use, and `CancellationError` when cancelled.
  public func plan(_ request: PlanRequest) async throws -> Plan {
    let directory = scratchDirectory.appending(
      path: "planner-\(UUID().uuidString)", directoryHint: .isDirectory)
    defer { try? FileManager.default.removeItem(at: directory) }
    let turn = ClaudeCodeCLI.Turn(
      prompt: request.prompt,
      model: model,
      systemPrompt: .replacing(try AgentRole.planner.systemPrompt()),
      outputSchema: try AgentRole.planner.outputSchema(),
      maxBudgetUSD: maxBudgetUSD,
      workingDirectory: directory)
    let result = try await backend.run(turn, onEvent: { _ in })
    // A cancelled turn still reports a result, which isn't an answer.
    try Task.checkCancellation()
    return try Answer(result).plan(for: request)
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

    init(_ result: ClaudeCodeResult) throws {
      if result.subtype == .errorMaxBudgetUSD || result.subtype == .errorMaxTurns {
        throw CrampetError(
          code: .budgetExceeded,
          message: "The Planner stopped before it answered (\(result.subtype!))")
      }
      guard !result.isError else {
        throw CrampetError(
          code: .agentBackendUnavailable,
          message: "The Planner's turn failed: \(result.text ?? "no reason given")",
          hint: "Check the agent sign-in in Settings, or run `crampet doctor`")
      }
      guard let output = result.structuredOutput else {
        throw CrampetError.malformed("It answered without the structured plan.")
      }
      do {
        self = try JSONDecoder().decode(Self.self, from: output)
      } catch {
        throw CrampetError.malformed("\(error)")
      }
    }

    /// The `Plan`, refused when it reuses a flow or names a variable or secret the request
    /// doesn't have, or breaks `Plan`'s invariants.
    func plan(for request: PlanRequest) throws -> Plan {
      let flows = Set(request.flows.map(\.id))
      if let unknown = reusedFlows.first(where: { !flows.contains($0) }) {
        throw CrampetError.malformed("It reuses `\(unknown)`, which the project lacks.")
      }
      // A value typed where a name belongs must never reach a plan, which the UI shows and logs.
      if let bad = (vars + secrets).first(where: { !$0.isVariableName }) {
        throw CrampetError.malformed("`\(bad)` isn't a variable or secret name.")
      }
      do {
        return try Plan(
          intents: intents.map(\.trimmed), reusedFlows: reusedFlows, vars: vars,
          secrets: secrets, openQuestions: openQuestions.map { Plan.Question($0.trimmed) })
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
    var sections = ["<intent>\n\(intent)\n</intent>"]
    sections.append(
      "<flows>\n"
        + (flows.isEmpty
          ? "(none)" : flows.map { "\($0.id): \($0.name) — \($0.intent)" }.joined(separator: "\n"))
        + "\n</flows>")
    sections.append("<vars>\n\(vars.isEmpty ? "(none)" : vars.joined(separator: "\n"))\n</vars>")
    sections.append(
      "<secrets>\n\(secrets.isEmpty ? "(none)" : secrets.joined(separator: "\n"))\n</secrets>")
    if let revision {
      sections.append(
        """
        <previous_plan>
        \(revision.plan.description)
        </previous_plan>
        <feedback>
        \(revision.feedback)
        </feedback>
        Revise the previous plan as the feedback asks.
        """)
    }
    return sections.joined(separator: "\n")
  }
}

extension Plan {
  /// The plan as the Planner reads it back when it revises it.
  fileprivate var description: String {
    var lines = [
      "Reused flows: \(reusedFlows.isEmpty ? "(none)" : reusedFlows.map(\.rawValue).joined(separator: ", "))"
    ]
    lines.append("Steps:")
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
      code: .invalidArguments, message: "The Planner's answer isn't a usable plan: \(detail)",
      hint: "Try again, or reword the intent")
  }
}

extension String {
  fileprivate var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }

  /// An identifier: what `${vars.…}` and `${secrets.…}` take.
  fileprivate var isVariableName: Bool {
    guard let first, first.isASCII, first.isLetter || first == "_" else { return false }
    return allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_") }
  }
}
