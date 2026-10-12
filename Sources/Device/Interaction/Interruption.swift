/// An OS prompt that isn't part of any journey, and the button that answers it (D15): iOS's
/// "Save Password?" sheet, say. Which prompts a platform shows is its adapter's knowledge; a
/// project adds its own in `crampet.yaml`. The runner answers one only while a step waits, and
/// records it.
public struct Interruption: Sendable, Hashable, Codable {
  /// The prompt's title, exactly, in the device's language.
  public let title: String
  /// When set, the prompt's buttons must be exactly these, in order.
  public let buttons: [String]?
  /// The label of the button to press.
  public let press: String

  public init(title: String, buttons: [String]? = nil, press: String) {
    self.title = title
    self.buttons = buttons
    self.press = press
  }

  /// Whether `alert` is this prompt, with the button to press.
  public func matches(_ alert: DeviceAlert) -> Bool {
    alert.title == title && (buttons == nil || buttons == alert.buttons)
      && alert.buttons.contains(press)
  }
}
