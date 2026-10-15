import CrampetPrimitives

/// An alert-style prompt over the app: a system prompt (a permission request, "Save Password?")
/// or an alert of the app itself. Its texts come from the app or the system, so they're
/// untrusted, like any screen text.
public struct DeviceAlert: Codable, Sendable, Hashable {
  public let title: String?
  public let message: String?
  /// Button labels, in the order the prompt shows them.
  public let buttons: [String]

  public init(title: String?, message: String?, buttons: [String]) {
    self.title = title
    self.message = message
    self.buttons = buttons
  }
}

extension DeviceAlert {
  /// How to answer a prompt.
  public enum Action: Codable, Sendable, Hashable {
    /// The button that agrees ("Allow", "OK", "Continue"…), else the last one.
    case accept
    /// The button that declines ("Don't Allow", "Cancel", "Not Now"…), else the first one.
    case dismiss
    /// The button with exactly this label.
    case tapButton(String)
  }
}

extension DeviceAlert {
  /// With secrets' values shown as `${secrets.NAME}` in its texts, which are screen text.
  public func redacting(_ redaction: SecretRedaction) -> DeviceAlert {
    DeviceAlert(
      title: title.map(redaction.redacting), message: message.map(redaction.redacting),
      buttons: buttons.map(redaction.redacting))
  }
}
