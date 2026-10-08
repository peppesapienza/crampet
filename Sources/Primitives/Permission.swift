/// A platform permission an app can be granted or denied before a run, so no permission prompt
/// interrupts a flow. Not every platform can set every one: unsupported ones throw `UNSUPPORTED`
/// (the prompt is then handled in the flow, like any system alert).
public enum Permission: String, Codable, Sendable, Hashable, CaseIterable {
  case calendar
  case camera
  case contacts
  /// While the app is in use.
  case location
  case locationAlways
  case mediaLibrary
  case microphone
  case motion
  case notifications
  /// Full access to the photo library.
  case photos
  /// Adding photos only.
  case photosAddOnly
  case reminders
  case siri
}

extension Permission {
  public enum State: String, Codable, Sendable, Hashable {
    case granted
    case denied
    /// Never asked: the app prompts on next use.
    case notDetermined
  }
}
