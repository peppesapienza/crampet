import CrampetFlows

/// Turns a journey's intent into a `Plan`: one structured call, no tools (docs/06-agents.md §1).
/// Agents implements it (#28).
public protocol Planner: Sendable {
  func plan(_ request: PlanRequest) async throws -> Plan
}

/// What the Planner reads. #28 adds what it needs of the project (its environment's names).
public struct PlanRequest: Hashable, Sendable {
  /// The plan the human sent back, and why.
  public struct Revision: Hashable, Sendable {
    public let plan: Plan
    public let feedback: String

    public init(plan: Plan, feedback: String) {
      self.plan = plan
      self.feedback = feedback
    }
  }

  public let intent: String
  /// The project's flows, so it can reuse one (`auth.login`) instead of exploring it again.
  public let flows: [FlowSummary]
  public let revision: Revision?

  public init(intent: String, flows: [FlowSummary], revision: Revision? = nil) {
    self.intent = intent
    self.flows = flows
    self.revision = revision
  }
}
