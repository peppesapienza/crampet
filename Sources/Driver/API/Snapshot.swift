import CrampetPrimitives

public struct RawSnapshot: Codable, Sendable, Hashable {
  public let app: Node
  /// Alerts, permission prompts and the keyboard (SpringBoard on iOS).
  public let system: [Node]
  public let screen: Size
  public let orientation: Orientation
  public let durationMs: Int

  public init(
    app: Node, system: [Node], screen: Size, orientation: Orientation, durationMs: Int
  ) {
    self.app = app
    self.system = system
    self.screen = screen
    self.orientation = orientation
    self.durationMs = durationMs
  }
}

extension RawSnapshot {
  public struct Node: Codable, Sendable, Hashable {
    /// Platform-native type (`XCUIElement.ElementType` name on iOS, widget class on Android).
    public let elementType: ElementType
    public let identifier: String?
    public let label: String?
    public let title: String?
    public let value: String?
    public let placeholder: String?
    public let frame: Rect
    public let isEnabled: Bool
    public let isSelected: Bool
    /// Keyboard focus: the field typing goes into (on iOS, not XCTest's tvOS-only `hasFocus`).
    public let hasFocus: Bool
    public let children: [Node]

    public init(
      elementType: ElementType,
      identifier: String? = nil,
      label: String? = nil,
      title: String? = nil,
      value: String? = nil,
      placeholder: String? = nil,
      frame: Rect,
      isEnabled: Bool = true,
      isSelected: Bool = false,
      hasFocus: Bool = false,
      children: [Node] = []
    ) {
      self.elementType = elementType
      self.identifier = identifier
      self.label = label
      self.title = title
      self.value = value
      self.placeholder = placeholder
      self.frame = frame
      self.isEnabled = isEnabled
      self.isSelected = isSelected
      self.hasFocus = hasFocus
      self.children = children
    }
  }
}

extension RawSnapshot {
  public enum Orientation: String, Codable, Sendable {
    case portrait
    case portraitUpsideDown
    case landscapeLeft
    case landscapeRight
  }
}
