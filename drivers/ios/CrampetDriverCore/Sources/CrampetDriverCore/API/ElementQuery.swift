/// Exact-match identity used to re-find an element at action time; the fields are ANDed filters.
///
/// A query always carries at least one identity key (`identifier`, `label` or `text`):
/// `elementType` and `index` only narrow, and alone would be a positional guess the driver refuses.
/// The builder can't express a keyless query and decoding one fails (`INVALID_ARGS`).
///
/// ```swift
/// .identifier("details.close")
/// .label("Pay").type(.button)
/// .identifier("row").label("Single-use card").index(1)
/// ```
public struct ElementQuery: Codable, Sendable, Hashable, CustomStringConvertible {
  /// Echoed from the snapshot node, never invented by the host.
  public private(set) var elementType: ElementType?
  public private(set) var identifier: String?
  public private(set) var label: String?
  /// Matches the visible text (`title`, or `label` for static text on iOS).
  public private(set) var text: String?
  /// Zero-based, in tree order.
  public private(set) var index: Int?

  /// The set filters, e.g. `type=button label="Pay"` or `identifier="row" index=1`.
  public var description: String {
    [
      elementType.map { "type=\($0)" },
      // Escaped: the app's text mustn't break the line it's quoted in (an agent's error result).
      identifier.map { "identifier=\($0.debugDescription)" },
      label.map { "label=\($0.debugDescription)" },
      text.map { "text=\($0.debugDescription)" },
      index.map { "index=\($0)" },
    ]
    .compactMap { $0 }
    .joined(separator: " ")
  }

  private enum CodingKeys: String, CodingKey {
    case elementType, identifier, label, text, index
  }

  private init(key: WritableKeyPath<ElementQuery, String?>, _ value: String) {
    self[keyPath: key] = value
  }

  /// Builds a query from a node's optional fields; `nil` when `identifier`, `label` and `text`
  /// are all `nil`. Only `nil` counts as absent: snapshots already turn empty strings into `nil`.
  public init?(
    elementType: ElementType? = nil,
    identifier: String? = nil,
    label: String? = nil,
    text: String? = nil,
    index: Int? = nil
  ) {
    guard identifier != nil || label != nil || text != nil else { return nil }
    self.elementType = elementType
    self.identifier = identifier
    self.label = label
    self.text = text
    self.index = index
  }

  public init(from decoder: any Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    guard
      let query = ElementQuery(
        elementType: try container.decodeIfPresent(ElementType.self, forKey: .elementType),
        identifier: try container.decodeIfPresent(String.self, forKey: .identifier),
        label: try container.decodeIfPresent(String.self, forKey: .label),
        text: try container.decodeIfPresent(String.self, forKey: .text),
        index: try container.decodeIfPresent(Int.self, forKey: .index)
      )
    else {
      throw DecodingError.dataCorrupted(
        DecodingError.Context(
          codingPath: decoder.codingPath,
          debugDescription: "ElementQuery needs identifier, label or text"))
    }
    self = query
  }

  // MARK: Entry points (each sets an identity key)

  public static func identifier(_ value: String) -> ElementQuery {
    ElementQuery(key: \.identifier, value)
  }

  public static func label(_ value: String) -> ElementQuery {
    ElementQuery(key: \.label, value)
  }

  public static func text(_ value: String) -> ElementQuery {
    ElementQuery(key: \.text, value)
  }

  // MARK: Modifiers (return a copy)

  public func identifier(_ value: String) -> ElementQuery { with(\.identifier, value) }

  public func label(_ value: String) -> ElementQuery { with(\.label, value) }

  public func text(_ value: String) -> ElementQuery { with(\.text, value) }

  /// Narrows to one element type. Never the whole query.
  public func type(_ elementType: ElementType) -> ElementQuery { with(\.elementType, elementType) }

  /// Picks the n-th match (zero-based, tree order). Never the whole query.
  public func index(_ index: Int) -> ElementQuery { with(\.index, index) }

  private func with<Value>(_ key: WritableKeyPath<ElementQuery, Value?>, _ value: Value)
    -> ElementQuery
  {
    var copy = self
    copy[keyPath: key] = value
    return copy
  }
}
