import CrampetPrimitives

/// The Operator: walks the approved plan on the device through Crampet's tools, which record the
/// session's `InteractionTrace` (docs/06-agents.md §1). Agents implements it (#29).
///
/// A turn ends when the agent calls `finish` or `ask_user`; the next turn resumes the same agent
/// conversation (`claude --resume`), so the session names it.
public protocol Explorer: Sendable {
  func explore(_ turn: ExplorationTurn, in session: SessionID) async throws -> ExplorationOutcome
}

public enum ExplorationTurn: Hashable, Sendable {
  /// The first turn, once the plan's reused flows have run.
  case start(Plan)
  /// The human's answer to the agent's last question.
  case answer(String)
  /// Why the human rejected the recording; the agent goes on from the current screen.
  case feedback(String)
}

public enum ExplorationOutcome: Hashable, Sendable {
  case finished(ExplorationReport)
  /// The agent called `ask_user`, or a dangerous action was refused and it was told to.
  case asked(question: String)
}

/// What the agent's `finish` call says about the recording, for the human's review.
public struct ExplorationReport: Hashable, Sendable {
  public let summary: String
  /// Checks the agent suggests ending the flow with, in words, for review. Synthesis reads them
  /// from the trace's `finish` entry, where each has its element (D68).
  public let proposedAssertions: [String]

  public init(summary: String, proposedAssertions: [String] = []) {
    self.summary = summary
    self.proposedAssertions = proposedAssertions
  }
}
