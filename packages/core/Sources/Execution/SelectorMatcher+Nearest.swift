import CrampetDevice
import CrampetFlows
import CrampetPrimitives

extension SelectorMatcher {
  /// An element close to a selector that matched nothing, and why: what a reader of a divergence
  /// looks at first (`button "Delete card"` for a missing `label: "Delete"`).
  public struct Candidate: Hashable, Sendable {
    public let node: ElementNode
    /// Strongest first.
    public let likenesses: [Likeness]
  }

  /// How an element's attribute compares with one of the selector's keys, both normalised (D16).
  public struct Likeness: Hashable, Sendable {
    public enum Key: String, Hashable, Sendable {
      case identifier, label, text, value
    }

    public enum Kind: Hashable, Sendable {
      case equal
      /// The element's string holds the selector's (`Delete card` for `Delete`).
      case contains
      /// The selector's string holds the element's.
      case containedIn
      /// A word in common, ignoring case.
      case sharesWord
      /// The element's role, when the selector names one.
      case role
    }

    /// `nil` for `.role`.
    public let key: Key?
    public let kind: Kind

    public init(key: Key?, kind: Kind) {
      self.key = key
      self.kind = kind
    }

    var weight: Int {
      switch kind {
      case .equal: 4
      case .contains, .containedIn: 3
      case .sharesWord, .role: 1
      }
    }
  }

  /// Up to `limit` elements of `snapshot` closest to `selector`, the closest first, in tree order
  /// when tied; none share anything with it but its role. Unlike `match`, it looks at system
  /// surfaces too: an alert's buttons are what a missed `handleAlert` tap is nearest to.
  /// Relations and `index` are ignored, and a key whose variable `variables` can't give is
  /// skipped, so a reader without the run's values still gets candidates.
  public func nearest(to selector: ElementSelector, in snapshot: Snapshot, limit: Int = 3)
    -> [Candidate]
  {
    let keys: [(Likeness.Key, ElementSelector.TextMatch?)] = [
      (.identifier, selector.identifier), (.label, selector.label), (.text, selector.text),
      (.value, selector.value),
    ]
    let wanted = keys.compactMap { key, match in
      match.flatMap { $0.comparable(variables) }.map { (key, $0) }
    }
    let nodes = snapshot.root.children.flatMap(\.preOrder) + snapshot.system.flatMap(\.preOrder)
    let scored = nodes.compactMap { node -> (Candidate, Int)? in
      var likenesses = wanted.compactMap { key, string in
        node.string(for: key).flatMap { Likeness.Kind(string, against: $0) }
          .map { Likeness(key: key, kind: $0) }
      }
      guard !likenesses.isEmpty else { return nil }
      if let role = selector.role, node.role == role {
        likenesses.append(Likeness(key: nil, kind: .role))
      }
      likenesses.sort { $0.weight > $1.weight }
      return (Candidate(node: node, likenesses: likenesses), likenesses.map(\.weight).reduce(0, +))
    }
    // Ties keep tree order.
    let ranked = scored.enumerated().sorted {
      ($0.element.1, -$0.offset) > ($1.element.1, -$1.offset)
    }
    return ranked.prefix(limit).map { $0.element.0 }
  }
}

extension ElementSelector.TextMatch {
  /// The string to compare with, normalised: a template resolved, a pattern as written. `nil`
  /// when a variable can't be resolved.
  fileprivate func comparable(_ variables: (Template.Variable) throws -> String) -> String? {
    let string =
      switch self {
      case .equals(let template), .contains(let template): try? template.resolved(variables)
      case .matches(let pattern): pattern
      }
    return string?.normalisedForMatching
  }
}

extension SelectorMatcher.Likeness.Kind {
  /// How `element` compares with `wanted`, both normalised; `nil` when they share nothing.
  fileprivate init?(_ wanted: String, against element: String) {
    let element = element.normalisedForMatching
    guard !wanted.isEmpty, !element.isEmpty else { return nil }
    if element == wanted {
      self = .equal
    } else if element.contains(wanted) {
      self = .contains
    } else if wanted.contains(element) {
      self = .containedIn
    } else if !Set(element.lowercased().split(separator: " "))
      .isDisjoint(with: wanted.lowercased().split(separator: " "))
    {
      self = .sharesWord
    } else {
      return nil
    }
  }
}

extension ElementNode {
  fileprivate func string(for key: SelectorMatcher.Likeness.Key) -> String? {
    switch key {
    case .identifier: identifier
    case .label: label
    case .text: text
    case .value: value
    }
  }
}
