import CrampetPrimitives

/// Which element a step means, by what a user or the accessibility tree can see: never by
/// coordinates from an earlier snapshot (docs/04-flow-format.md, Selectors). Matched on the host
/// by Execution's `SelectorMatcher`; all keys must match.
///
/// Named `ElementSelector`, not `Selector`, which Objective-C already defines on Apple platforms.
public struct ElementSelector: Hashable, Sendable {
  /// `id`: iOS `accessibilityIdentifier`, Android `resource-id` / Compose `testTag`.
  public let identifier: TextMatch?
  public let role: Role?
  /// iOS `accessibilityLabel`, Android `content-desc`.
  public let label: TextMatch?
  /// The text shown on screen.
  public let text: TextMatch?
  public let value: TextMatch?
  /// Which match to take, counting from 0 in tree order, when the other keys match several.
  public let index: Int?
  /// Where the element is relative to others, in `Relation.Kind` order (the order the flow format
  /// writes them), so equal selectors compare equal however they were built.
  public let relations: [Relation]
  /// Normalised screen coordinates (0…1). Grade F, and never combined with other keys.
  public let point: Point?

  /// - Throws: `FLOW_INVALID` for an empty selector, a `point` with other keys or outside 0…1, a
  ///   negative `index`, or a secret in any key (selectors are logged and shown in reviews).
  public init(
    identifier: TextMatch? = nil, role: Role? = nil, label: TextMatch? = nil,
    text: TextMatch? = nil, value: TextMatch? = nil, index: Int? = nil,
    relations: [Relation] = [], point: Point? = nil
  ) throws {
    self.identifier = identifier
    self.role = role
    self.label = label
    self.text = text
    self.value = value
    self.index = index
    self.relations = relations.sorted { $0.kind.order < $1.kind.order }
    self.point = point

    if let point {
      guard !hasNonPointKeys else {
        throw CrampetError.flowInvalid("A `point` selector can't have other keys")
      }
      guard (0...1).contains(point.x), (0...1).contains(point.y) else {
        throw CrampetError.flowInvalid(
          "`point` is normalised: x and y go from 0 to 1, not \(point.x), \(point.y)")
      }
    }
    guard point != nil || hasNonPointKeys else {
      throw CrampetError.flowInvalid("A selector needs at least one key")
    }
    if let index, index < 0 {
      throw CrampetError.flowInvalid("`index` counts from 0, so it can't be \(index)")
    }
    if textMatches.contains(where: \.containsSecret) {
      throw CrampetError.flowInvalid(
        "A selector can't use ${secrets.…}", hint: "Selectors are logged and shown in reviews")
    }
    if let duplicate = relations.map(\.kind).firstDuplicate {
      throw CrampetError.flowInvalid("A selector can have `\(duplicate.rawValue)` only once")
    }
  }

  /// The string keys it uses.
  var textMatches: [TextMatch] { [identifier, label, text, value].compactMap(\.self) }

  private var hasNonPointKeys: Bool {
    role != nil || index != nil || !relations.isEmpty || !textMatches.isEmpty
  }
}

extension ElementSelector {
  /// How a string key compares (D16): exactly by default, after normalising both sides
  /// (trimmed, whitespace collapsed, Unicode NFC); `contains` and `matches` are opt-in and lower
  /// the selector's grade by one.
  public enum TextMatch: Hashable, Sendable {
    case equals(Template)
    case contains(Template)
    /// A regular expression the whole string must match. No variables: it's checked when the flow
    /// is read.
    case matches(String)

    /// - Throws: `FLOW_INVALID` when `pattern` isn't a valid regular expression.
    public static func matching(_ pattern: String) throws -> Self {
      do {
        _ = try Regex(pattern)
      } catch {
        throw CrampetError.flowInvalid("`\(pattern)` isn't a valid regular expression: \(error)")
      }
      return .matches(pattern)
    }

    /// Whether it's `contains` or `matches`.
    public var isLoose: Bool {
      if case .equals = self { false } else { true }
    }

    var containsSecret: Bool {
      switch self {
      case .equals(let template), .contains(let template): template.containsSecret
      case .matches: false
      }
    }

    /// How a flow file spells it.
    var key: CodingKeys {
      switch self {
      case .equals: .equals
      case .contains: .contains
      case .matches: .matches
      }
    }

    /// The template or pattern, as written in a flow file.
    var source: String {
      switch self {
      case .equals(let template), .contains(let template): template.description
      case .matches(let pattern): pattern
      }
    }
  }

  /// Where an element is relative to another, itself found by a selector.
  public struct Relation: Hashable, Sendable {
    /// The raw value is its key in a selector.
    public enum Kind: String, CaseIterable, Sendable, CodingKey {
      /// Inside an element matching the selector.
      case childOf
      /// Has a descendant matching the selector.
      case containsChild
      /// Entirely below an element matching the selector.
      case below
      /// Entirely above an element matching the selector.
      case above

      var order: Int { Self.allCases.firstIndex(of: self)! }
    }

    public let kind: Kind
    public let selector: ElementSelector

    public init(_ kind: Kind, _ selector: ElementSelector) {
      self.kind = kind
      self.selector = selector
    }

    public static func childOf(_ selector: ElementSelector) -> Self { Self(.childOf, selector) }
    public static func containsChild(_ selector: ElementSelector) -> Self {
      Self(.containsChild, selector)
    }
    public static func below(_ selector: ElementSelector) -> Self { Self(.below, selector) }
    public static func above(_ selector: ElementSelector) -> Self { Self(.above, selector) }
  }
}
