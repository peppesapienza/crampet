import CrampetPrimitives

/// What a project window shows: the sidebar's selection, restored with `@SceneStorage`.
public enum Route: Hashable, Codable, Sendable {
  case overview
  /// A new flow from a journey in words (#41).
  case author
  case flows
  case runs
  case healInbox
  case environments
  /// The coding agents and each role's agent and model (#197).
  case agents
  /// One of the sidebar's live or recent sessions.
  case session(SessionID)

  /// The sidebar's places, in order, above its settings.
  public static let places: [Route] = [
    .overview, .author, .flows, .runs, .healInbox, .environments,
  ]

  /// The sidebar's Settings section, above its sessions, as the prototype draws it.
  public static let settings: [Route] = [.agents]
}
