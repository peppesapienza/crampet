import CrampetPrimitives

public struct RawSnapshot: Codable, Sendable, Hashable {
  public let app: RawNode
  /// Alerts, permission prompts and the keyboard (SpringBoard on iOS).
  public let system: [RawNode]
  public let screen: Size
  public let orientation: Orientation
  public let durationMs: Int

  public init(
    app: RawNode, system: [RawNode], screen: Size, orientation: Orientation, durationMs: Int
  ) {
    self.app = app
    self.system = system
    self.screen = screen
    self.orientation = orientation
    self.durationMs = durationMs
  }
}

public struct RawNode: Codable, Sendable, Hashable {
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
  public let hasFocus: Bool
  public let children: [RawNode]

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
    children: [RawNode] = []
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

public enum Orientation: String, Codable, Sendable {
  case portrait
  case portraitUpsideDown
  case landscapeLeft
  case landscapeRight
}
