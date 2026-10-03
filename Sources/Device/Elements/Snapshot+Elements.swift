import CrampetPrimitives
import Foundation

extension Snapshot {
  /// The node with `ref` and whether it's on a system surface (an alert, a prompt, the keyboard)
  /// rather than in the app.
  public func element(_ ref: ElementRef) -> (node: ElementNode, isSystem: Bool)? {
    if let node = root.first(where: { $0.ref == ref }) { return (node, false) }
    for surface in system {
      if let node = surface.first(where: { $0.ref == ref }) { return (node, true) }
    }
    return nil
  }

  /// The highest ref number in this snapshot.
  public var lastRefNumber: Int {
    ([root] + system).flatMap(\.preOrder).compactMap(\.ref.number).max() ?? 0
  }

  /// The identity query the driver will resolve to exactly `node` (docs/05-device-layer.md §1.1):
  /// the identifier when there is one, else the native type with the label, else with the text;
  /// an index only when other app elements match the same query. `nil` when the node has none of
  /// identifier, label and text, so it can't be acted on by identity.
  public func query(for node: ElementNode) -> ElementQuery? {
    let candidates = [
      node.identifier.flatMap { ElementQuery(identifier: $0) },
      node.identifier.flatMap { identifier in
        node.label.flatMap {
          ElementQuery(nativeType: node.nativeType, identifier: identifier, label: $0)
        }
      },
      node.label.flatMap { ElementQuery(nativeType: node.nativeType, label: $0) },
      node.text.flatMap { ElementQuery(nativeType: node.nativeType, text: $0) },
    ].compactMap(\.self)
    // The driver searches the app's descendants, in tree order.
    let elements = root.children.flatMap(\.preOrder)
    var fallback: ElementQuery?
    for query in candidates {
      let matches = elements.filter(query.matches)
      if matches.count == 1 { return query }
      if fallback == nil, let position = matches.firstIndex(where: { $0.ref == node.ref }) {
        fallback = query.index(position)
      }
    }
    return fallback
  }

  /// Whether `other` shows the same thing: the same elements and attributes, refs and generation
  /// aside.
  public func sameContent(as other: Snapshot) -> Bool {
    root.sameContent(as: other.root) && system.count == other.system.count
      && zip(system, other.system).allSatisfy { $0.sameContent(as: $1) }
  }
}

extension ElementNode {
  /// This node and its descendants, parents first.
  public var preOrder: [ElementNode] {
    [self] + children.flatMap(\.preOrder)
  }

  func first(where predicate: (ElementNode) -> Bool) -> ElementNode? {
    if predicate(self) { return self }
    for child in children {
      if let found = child.first(where: predicate) { return found }
    }
    return nil
  }

  func sameContent(as other: ElementNode) -> Bool {
    role == other.role && nativeType == other.nativeType && identifier == other.identifier
      && label == other.label && text == other.text && value == other.value
      && placeholder == other.placeholder && frame == other.frame && traits == other.traits
      && children.count == other.children.count
      && zip(children, other.children).allSatisfy { $0.sameContent(as: $1) }
  }
}

extension ElementRef {
  /// `12` for `e12`.
  public var number: Int? {
    rawValue.hasPrefix("e") ? Int(rawValue.dropFirst()) : nil
  }
}
