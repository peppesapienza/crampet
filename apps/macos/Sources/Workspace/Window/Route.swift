import CrampetPrimitives

/// What a project window shows: the sidebar's selection, restored with `@SceneStorage`.
public enum Route: Hashable, Codable, Sendable {
  case overview
  case flows
  case runs
  case healInbox
  case environments
  /// One of the sidebar's live or recent sessions.
  case session(SessionID)

  /// The sidebar's places, in order, above its sessions.
  public static let places: [Route] = [.overview, .flows, .runs, .healInbox, .environments]
}
