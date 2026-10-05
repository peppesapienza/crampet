/// Where an app is in its lifecycle, as the UI driver sees it.
public enum AppState: String, Codable, Sendable, Hashable {
  case notRunning
  /// Running, but not on screen (including suspended).
  case background
  case foreground
  /// The platform didn't say.
  case unknown
}
