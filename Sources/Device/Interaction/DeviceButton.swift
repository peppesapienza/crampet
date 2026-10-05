/// A hardware or system button a `UIDriver` can press.
public enum DeviceButton: String, Codable, Sendable, Hashable, CaseIterable {
  /// Leaves the app for the home screen; the app goes to the background.
  case home
  /// Android's back button. iOS has none.
  case back
}
