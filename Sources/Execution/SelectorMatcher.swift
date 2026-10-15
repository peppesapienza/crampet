import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation

/// Finds the element a selector means in a snapshot (docs/04-flow-format.md, Selectors). One
/// implementation for the runner, the healer's verification and every platform:
/// - Every key must match. String keys compare after normalising both sides (D16); `role` exactly.
/// - A relation holds against any element its own selector matches (D24).
/// - A node nested in its twin counts once, as the outer one; so does a static text that only
///   repeats its parent's name, when the selector matches the parent too (D21).
/// - It searches the app's descendants in tree order, as the driver does: not the application
///   itself, nor system surfaces, whose alerts are `handleAlert` steps and runner policy (D15).
/// - Whether the element is on screen is up to the step: the driver scrolls a target into view.
///
/// It reports what it found rather than throwing: the runner polls until exactly one element
/// matches (D14), and `assertNotVisible` waits for none.
public struct SelectorMatcher: Sendable {
  public enum Match: Hashable, Sendable {
    case one(ElementNode)
    case none
    /// Every match, in tree order.
    case ambiguous([ElementNode])
  }

  /// Which of a target's selectors gave the match.
  public enum Source: Hashable, Sendable {
    case selector
    /// The fallback at this index: a pass, reported as selector drift.
    case fallback(Int)
  }

  private let variables: @Sendable (Template.Variable) throws -> String

  /// - Parameter variables: the value of a variable in a selector's strings. Selectors never hold
  ///   secrets, so it's never asked for one.
  public init(variables: @escaping @Sendable (Template.Variable) throws -> String) {
    self.variables = variables
  }

  /// - Throws: `INVALID_ARGS` for a `point` selector, which names a place rather than an element;
  ///   whatever `variables` throws.
  public func match(_ selector: ElementSelector, in snapshot: Snapshot) throws -> Match {
    guard selector.point == nil else {
      throw CrampetError(
        code: .invalidArguments, message: "A `point` selector names a place, not an element")
    }
    let elements = snapshot.root.children.flatMap {
      $0.located(under: snapshot.root, countedAs: nil, path: [])
    }
    return Match(try matches(selector, among: elements).withoutEchoes.map(\.node))
  }

  /// The target's selector, else its first fallback that matches exactly one element. When none
  /// does, the first ambiguous result, so a timeout says the selector matched too much rather than
  /// nothing; otherwise the selector's `.none`.
  public func match(_ target: Step.Target, in snapshot: Snapshot) throws -> (
    match: Match, source: Source
  ) {
    let primary = try match(target.selector, in: snapshot)
    if case .one = primary { return (primary, .selector) }
    var miss = (match: primary, source: Source.selector)
    for (index, fallback) in target.fallbacks.enumerated() {
      let match = try match(fallback, in: snapshot)
      if case .one = match { return (match, .fallback(index)) }
      if case .ambiguous = match, case .none = miss.match { miss = (match, .fallback(index)) }
    }
    return miss
  }

  /// Whether `string` is what `expected` asks for, compared as a selector key is (D16): for
  /// `assertText`.
  func accepts(_ string: String?, _ expected: ElementSelector.TextMatch) throws -> Bool {
    try expected.accepts(string, variables: variables)
  }

  private func matches(_ selector: ElementSelector, among elements: [Located]) throws -> [Located] {
    var found = try elements.filter { try selector.accepts($0.node, variables: variables) }
    for (relation, anchor) in selector.relations {
      let anchors = try matches(anchor, among: elements)
      found = found.filter { relation.holds(for: $0, anchors: anchors) }
    }
    // Relations see every match (an anchor's echo included); an index counts what a user sees.
    guard let index = selector.index else { return found }
    let distinct = found.withoutEchoes
    return distinct.indices.contains(index) ? [distinct[index]] : []
  }
}

/// An element, the element its parent counts as, and the refs of its ancestors below the
/// application, for relations.
private struct Located {
  let node: ElementNode
  /// `nil` at the top, under the application.
  let parent: ElementNode?
  let ancestors: [ElementRef]
}

extension ElementNode {
  /// This node and its descendants in tree order, leaving out a node nested in its twin (D21).
  /// The twin's own descendants stay, as the outer one's children.
  ///
  /// - Parameter counted: the element `parent` counts as: itself, or the outer one of a twin.
  fileprivate func located(
    under parent: ElementNode, countedAs counted: ElementNode?, path: [ElementRef]
  ) -> [Located] {
    let isTwin = isTwin(of: parent)
    let own = isTwin ? [] : [Located(node: self, parent: counted, ancestors: path)]
    return own
      + children.flatMap {
        $0.located(under: self, countedAs: isTwin ? counted : self, path: path + [ref])
      }
  }
}

extension [Located] {
  /// These without a static text that only repeats the name of a parent that's here too: it's
  /// the same element to a user (D21).
  fileprivate var withoutEchoes: [Located] {
    let refs = Set(map(\.node.ref))
    return filter { element in
      guard let parent = element.parent, refs.contains(parent.ref) else { return true }
      return !element.node.repeatsName(of: parent)
    }
  }
}

extension ElementSelector {
  /// Whether `node` has every key (relations and `index` aside).
  fileprivate func accepts(
    _ node: ElementNode, variables: (Template.Variable) throws -> String
  ) throws -> Bool {
    if let role, node.role != role { return false }
    let keys = [
      (identifier, node.identifier), (label, node.label), (text, node.text), (value, node.value),
    ]
    for case (let match?, let string) in keys {
      guard try match.accepts(string, variables: variables) else { return false }
    }
    return true
  }
}

extension ElementSelector.TextMatch {
  /// Whether `string` matches, both sides normalised (D16). A missing attribute never matches.
  fileprivate func accepts(
    _ string: String?, variables: (Template.Variable) throws -> String
  ) throws -> Bool {
    guard let string = string?.normalisedForMatching else { return false }
    switch self {
    case .equals(let template):
      return try template.resolved(variables).normalisedForMatching == string
    case .contains(let template):
      return string.contains(try template.resolved(variables).normalisedForMatching)
    case .matches(let pattern):
      guard let regex = try? Regex(pattern) else {
        throw CrampetError(
          code: .flowInvalid, message: "`\(pattern)` isn't a valid regular expression")
      }
      return (try? regex.wholeMatch(in: string)) != nil
    }
  }
}

extension SelectorMatcher.Match {
  /// `nodes`, in tree order, as a match.
  init(_ nodes: [ElementNode]) {
    self =
      switch nodes.count {
      case 0: .none
      case 1: .one(nodes[0])
      default: .ambiguous(nodes)
      }
  }

  /// Every element it matched, in tree order.
  var nodes: [ElementNode] {
    switch self {
    case .one(let node): [node]
    case .none: []
    case .ambiguous(let nodes): nodes
    }
  }
}

extension ElementSelector.Relation {
  /// Whether `element` stands in this relation to any of `anchors` (D24). `below` and `above`
  /// mean entirely: no vertical overlap.
  fileprivate func holds(for element: Located, anchors: [Located]) -> Bool {
    anchors.contains { anchor in
      switch self {
      case .childOf: element.ancestors.contains(anchor.node.ref)
      case .containsChild: anchor.ancestors.contains(element.node.ref)
      case .below: element.node.frame.y >= anchor.node.frame.maxY
      case .above: element.node.frame.maxY <= anchor.node.frame.y
      }
    }
  }
}

extension String {
  /// Trimmed, runs of whitespace collapsed to one space, Unicode NFC (D16).
  fileprivate var normalisedForMatching: String {
    precomposedStringWithCanonicalMapping.split(whereSeparator: \.isWhitespace)
      .joined(separator: " ")
  }
}
