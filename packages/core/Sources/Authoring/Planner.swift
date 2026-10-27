import CrampetFlows

/// Turns a journey's intent into a `Plan`: one structured call, no tools (docs/06-agents.md §1).
/// Agents implements it (#28).
public protocol Planner: Sendable {
  func plan(_ request: PlanRequest) async throws -> Plan
}

/// What the Planner reads.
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
  /// The `${vars.…}` and `${secrets.…}` names the project's environments declare, never values.
  public let vars: [String]
  public let secrets: [String]
  public let revision: Revision?

  public init(
    intent: String, flows: [FlowSummary], vars: [String] = [], secrets: [String] = [],
    revision: Revision? = nil
  ) {
    self.intent = intent
    self.flows = flows
    self.vars = vars
    self.secrets = secrets
    self.revision = revision
  }
}
