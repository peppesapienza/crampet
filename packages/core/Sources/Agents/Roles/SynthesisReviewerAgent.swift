import CrampetAuthoring
import CrampetFlows
import CrampetPrimitives
import Foundation

/// The Synthesiser pass on an agent backend: one structured turn, no tools, answering with a patch
/// on the draft (docs/06-agents.md §1). `ReviewPatch` refuses a patch that drops or loosens an
/// assertion, whatever the prompt said (boundary 6).
public struct SynthesisReviewerAgent: SynthesisReviewer {
  let backend: any AgentBackend
  let model: ClaudeModel
  let scratchDirectory: URL
  let maxBudgetUSD: Double?

  /// - Parameters:
  ///   - scratchDirectory: Holds the role's working directory, always the same one so Claude
  ///     Code's transcripts of its calls land in one folder.
  ///   - maxBudgetUSD: Claude Code's spending cap for the call; a single-call role has no budget
  ///     of its own (D38), so none by default.
  public init(
    backend: some AgentBackend, model: ClaudeModel = AgentRole.synthesizer.defaultModel,
    scratchDirectory: URL, maxBudgetUSD: Double? = nil
  ) {
    self.backend = backend
    self.model = model
    self.scratchDirectory = scratchDirectory
    self.maxBudgetUSD = maxBudgetUSD
  }

  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when the turn fails, `BUDGET_EXCEEDED` when Claude
  ///   Code's caps stop it, `AGENT_OUTPUT_INVALID` when the answer isn't a patch or isn't one a
  ///   review may make, and `CancellationError` when cancelled.
  public func review(_ request: ReviewRequest) async throws -> ReviewPatch {
    let answer = try await backend.structuredAnswer(
      of: .synthesizer, named: "The Synthesiser pass", prompt: request.prompt, model: model,
      maxBudgetUSD: maxBudgetUSD, scratchDirectory: scratchDirectory,
      malformed: CrampetError.malformed)
    let patch = try Answer(decoding: answer).operations
    do {
      return try ReviewPatch(patch, on: request.draft)
    } catch {
      throw CrampetError.malformed(error.description)
    }
  }
}

extension SynthesisReviewerAgent {
  /// The structured answer, as `synthesizer.schema.json` describes it.
  private struct Answer: Decodable {
    let operations: FlowPatch

    init(decoding output: Data) throws {
      do {
        self = try JSONDecoder().decode(Self.self, from: output)
      } catch {
        throw CrampetError.malformed("\(error)")
      }
    }
  }
}

// MARK: - The prompt

extension ReviewRequest {
  /// The role's input (docs/06-agents.md §1): the draft in its canonical YAML, the approved
  /// plan's steps and what the Operator said at the end, each in a tag, as data.
  var prompt: String {
    [
      [draft.yaml].section("draft"),
      plan.intents.enumerated().map { "\($0.offset + 1). \($0.element)" }.section("plan"),
      ([report.summary] + report.proposedAssertions.map { "Proposed check: \($0)" })
        .section("summary"),
    ].joined(separator: "\n")
  }
}

extension CrampetError {
  fileprivate static func malformed(_ detail: String) -> CrampetError {
    CrampetError(
      code: .agentOutputInvalid,
      message: "The Synthesiser pass's answer isn't a patch a review may make: \(detail)",
      hint: "Try again, or keep the draft as it is")
  }
}
