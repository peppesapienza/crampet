import CrampetPrimitives
import Foundation

/// Names one element of one snapshot (`e12`). Valid only for the snapshot generation that
/// allocated it: a ref from an older `observe` must not be acted on.
public struct ElementRef: RawRepresentable, Hashable, Codable, Sendable, CustomStringConvertible {
  public let rawValue: String

  public init(rawValue: String) {
    self.rawValue = rawValue
  }

  /// `e<number>`.
  public init(_ number: Int) {
    self.init(rawValue: "e\(number)")
  }

  public init(from decoder: any Decoder) throws {
    self.init(rawValue: try decoder.singleValueContainer().decode(String.self))
  }

  public func encode(to encoder: any Encoder) throws {
    var container = encoder.singleValueContainer()
    try container.encode(rawValue)
  }

  public var description: String { rawValue }
}

extension ElementNode {
  /// State flags an element reports. Hittability isn't one: it depends on what's on top, so the
  /// driver decides it at action time.
  public struct Traits: OptionSet, Codable, Sendable, Hashable {
    public let rawValue: Int

    public init(rawValue: Int) {
      self.rawValue = rawValue
    }

    public static let enabled = Traits(rawValue: 1 << 0)
    public static let selected = Traits(rawValue: 1 << 1)
    public static let focused = Traits(rawValue: 1 << 2)
    public static let scrollable = Traits(rawValue: 1 << 3)
  }
}

/// One element of a normalised UI tree, the same on every platform (docs/03-domain-model.md).
/// Produced by the platform adapter from its driver's raw tree.
public struct ElementNode: Codable, Sendable, Hashable {
  public let ref: ElementRef
  public let role: Role
  /// The driver's own type (`toolbarButton`, `android.widget.Button`). Opaque here: only echoed
  /// into queries, so the driver re-finds the exact type (D2).
  public let nativeType: String
  /// iOS `accessibilityIdentifier`, Android `resource-id` / Compose `testTag`.
  public let identifier: String?
  /// iOS `accessibilityLabel`, Android `content-desc`.
  public let label: String?
  /// The text shown on screen.
  public let text: String?
  public let value: String?
  public let placeholder: String?
  /// Points, screen coordinates, origin top-left.
  public let frame: Rect
  public let traits: Traits
  public let children: [ElementNode]

  public init(
    ref: ElementRef,
    role: Role,
    nativeType: String,
    identifier: String? = nil,
    label: String? = nil,
    text: String? = nil,
    value: String? = nil,
    placeholder: String? = nil,
    frame: Rect,
    traits: Traits = .enabled,
    children: [ElementNode] = []
  ) {
    self.ref = ref
    self.role = role
    self.nativeType = nativeType
    self.identifier = identifier
    self.label = label
    self.text = text
    self.value = value
    self.placeholder = placeholder
    self.frame = frame
    self.traits = traits
    self.children = children
  }
}
