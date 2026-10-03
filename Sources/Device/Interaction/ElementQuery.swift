import CrampetPrimitives
import Foundation

/// The identity of one element, re-resolved by the driver at action time (docs/05-device-layer.md
/// §1.1). Exact-match attributes only; the fields are ANDed.
///
/// A query always has an identity key (`identifier`, `label` or `text`): `nativeType` and `index`
/// only narrow, and on their own would be a positional guess. `nativeType` is echoed from
/// `ElementNode.nativeType`, never derived from a `Role`.
public struct ElementQuery: Codable, Sendable, Hashable, CustomStringConvertible {
  public private(set) var nativeType: String?
  public private(set) var identifier: String?
  public private(set) var label: String?
  /// The visible text (`ElementNode.text`).
  public private(set) var text: String?
  /// Zero-based among the matches, in tree order.
  public private(set) var index: Int?

  /// `nil` when `identifier`, `label` and `text` are all `nil`.
  public init?(
    nativeType: String? = nil, identifier: String? = nil, label: String? = nil,
    text: String? = nil, index: Int? = nil
  ) {
    guard identifier != nil || label != nil || text != nil else { return nil }
    self.nativeType = nativeType
    self.identifier = identifier
    self.label = label
    self.text = text
    self.index = index
  }

  /// A copy that picks the `index`-th match.
  public func index(_ index: Int) -> ElementQuery {
    var copy = self
    copy.index = index
    return copy
  }

  /// Whether `node` has every attribute this query sets (ignoring `index`).
  public func matches(_ node: ElementNode) -> Bool {
    (nativeType == nil || node.nativeType == nativeType)
      && (identifier == nil || node.identifier == identifier)
      && (label == nil || node.label == label) && (text == nil || node.text == text)
  }

  /// e.g. `type=button label="Pay" index=1`.
  public var description: String {
    [
      nativeType.map { "type=\($0)" }, identifier.map { "identifier=\"\($0)\"" },
      label.map { "label=\"\($0)\"" }, text.map { "text=\"\($0)\"" }, index.map { "index=\($0)" },
    ]
    .compactMap(\.self).joined(separator: " ")
  }
}

/// What an action is aimed at.
public enum ElementTarget: Codable, Sendable, Hashable {
  /// The normal case: the driver re-finds the element and refuses if it moved further than
  /// allowed from `expectedFrame`.
  case element(ElementQuery, expectedFrame: Rect?)
  /// Only for explicit `point` selectors (grade F).
  case point(Point)
}

public enum ElementAction: Codable, Sendable, Hashable {
  case tap
  case doubleTap
  case longPress(Duration)
  /// `replace` clears the field first.
  case typeText(String, replace: Bool)
  case clear
  case scrollIntoView
}

/// How the driver carried out an action.
public struct ActionOutcome: Codable, Sendable, Hashable {
  public enum Method: String, Codable, Sendable {
    /// Through the element API.
    case element
    /// Tapped the centre of the frame it had just resolved (the API couldn't act).
    case coordinateAtResolvedFrame
    case point
  }

  public let method: Method
  public let resolvedFrame: Rect?
  public let matches: Int

  public init(method: Method, resolvedFrame: Rect?, matches: Int) {
    self.method = method
    self.resolvedFrame = resolvedFrame
    self.matches = matches
  }
}
