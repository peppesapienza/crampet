import CrampetPrimitives

/// What a list of a project's flows shows of each, and what the planner reads to reuse one
/// (docs/03-domain-model.md, Authoring): its header, without its steps.
public struct FlowSummary: Sendable, Hashable {
  public let id: FlowID
  public let name: String
  public let intent: String
  public let tags: [String]
  /// The environments it's restricted to (D41); empty for any.
  public let environments: [String]
  /// Its file's path under `.crampet/flows/`.
  public let path: String

  public init(
    id: FlowID, name: String, intent: String, tags: [String], environments: [String],
    path: String
  ) {
    self.id = id
    self.name = name
    self.intent = intent
    self.tags = tags
    self.environments = environments
    self.path = path
  }
}
