import CrampetFlows

/// The Synthesiser pass: one structured call, no tools, that polishes the `Synthesizer`'s draft
/// as a patch (docs/06-agents.md §1). Agents implements it (#30). It returns a `ReviewPatch`, so a
/// review that drops or loosens an assertion can't reach the flow (boundary 6).
public protocol SynthesisReviewer: Sendable {
  func review(_ request: ReviewRequest) async throws -> ReviewPatch
}

/// What the Synthesiser pass reads: the draft and a summary of how it was recorded.
public struct ReviewRequest: Hashable, Sendable {
  public let draft: Flow
  /// The approved plan, whose intents the draft's steps are grouped under.
  public let plan: Plan
  /// What the Operator's last `finish` said, with the checks it proposed in words.
  public let report: ExplorationReport

  public init(draft: Flow, plan: Plan, report: ExplorationReport) {
    self.draft = draft
    self.plan = plan
    self.report = report
  }
}
