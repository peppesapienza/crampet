/// A platform apps under test run on. v1 runs iOS only; the others exist so formats and ports name
/// them from the start (ADR-0008).
public enum Platform: String, Codable, Sendable, Hashable, CaseIterable {
  case ios
  case android
  case web
}
