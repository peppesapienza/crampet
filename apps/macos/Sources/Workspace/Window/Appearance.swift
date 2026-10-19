/// The app's color scheme setting (D57): stored with `@AppStorage(Appearance.storageKey)` and
/// applied to every scene with `.preferredColorScheme`, where `system` is `nil`.
public enum Appearance: String, CaseIterable, Codable, Sendable {
  case system
  case light
  case dark

  public static let storageKey = "appearance"
  /// Dark by default: the design is dark-first (D57).
  public static let standard = Appearance.dark
}
