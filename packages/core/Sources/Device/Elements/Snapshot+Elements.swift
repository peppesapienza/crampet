import CrampetPrimitives
import Foundation

extension Snapshot {
  /// The node with `ref` and whether it's on a system surface (an alert, a prompt, the keyboard)
  /// rather than in the app.
  public func element(_ ref: ElementRef) -> (node: ElementNode, isSystem: Bool)? {
    path(to: ref).map { ($0.nodes[0], $0.isSystem) }
  }

  /// The node with `ref` and the nodes it's nested in, nearest first: up to the application, which
  /// is no one's ancestor and so is left out, or to the system surface's root. `isSystem` says
  /// which.
  func path(to ref: ElementRef) -> (nodes: [ElementNode], isSystem: Bool)? {
    if var nodes = root.path(to: ref) {
      if nodes.count > 1 { nodes.removeLast() }
      return (nodes, false)
    }
    for surface in system {
      if let nodes = surface.path(to: ref) { return (nodes, true) }
    }
    return nil
  }

  /// The identity query the driver will resolve to exactly `node`: its identifier, else its native
  /// type with the label, else with the text, plus an index only when other app elements match the
  /// same query. `nil` when it has none of the three, so it can't be acted on by identity.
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

  /// The navigation bar's back button, as the platform tagged it.
  public var backButton: ElementNode? {
    root.first { $0.traits.contains(.goesBack) }
  }

  /// Whether an element on screen, the app's or a system surface's, has `text` as one of the texts
  /// an agent reads off it (`ElementNode.texts`).
  public func shows(text: String) -> Bool {
    element(showing: text) != nil
  }

  /// The first element, in pre-order and the app's before a system surface's, that `shows(text:)`
  /// finds `text` on.
  public func element(showing text: String) -> ElementNode? {
    let screen = Rect(size: screen)
    return ([root] + system).lazy.compactMap {
      $0.first { $0.texts.contains(text) && $0.frame.intersects(screen) }
    }.first
  }

  /// Whether the element `ref` names is on the screen: in the snapshot and not scrolled out of
  /// view.
  public func shows(_ ref: ElementRef) -> Bool {
    element(ref)?.node.frame.intersects(Rect(size: screen)) ?? false
  }

  /// Whether `other` shows the same thing: the same elements and attributes, refs and generation
  /// aside. `ignoringLayout` also sets aside frames and the keyboard's keys, so only whether a
  /// keyboard shows counts: what the app shows, not where. A keyboard coming back from minimized
  /// moves the whole layout without the app doing anything (#149).
  public func sameContent(as other: Snapshot, ignoringLayout: Bool = false) -> Bool {
    root.sameContent(as: other.root, ignoringLayout: ignoringLayout)
      && sameSystemSurfaces(as: other, ignoringLayout: ignoringLayout)
  }

  /// `sameContent` for the system surfaces alone, for comparing with a snapshot taken without them.
  func sameSystemSurfaces(as other: Snapshot, ignoringLayout: Bool = false) -> Bool {
    system.count == other.system.count
      && zip(system, other.system).allSatisfy {
        $0.sameContent(as: $1, ignoringLayout: ignoringLayout)
      }
  }
}

extension ElementNode {
  /// This node and its descendants, parents first.
  public var preOrder: [ElementNode] {
    [self] + children.flatMap(\.preOrder)
  }

  /// What it shows as text, for `assertText`: its text, else its value (a field's contents), else
  /// its label.
  public var shownText: String? { text ?? value ?? label }

  /// Every text it carries, for finding it by what an agent read: `shownText` is the one of them
  /// that counts when a flow asserts.
  var texts: [String] { [text, label, value].compactMap(\.self) }

  /// The first node in pre-order, this one included, that satisfies `predicate`; it stops there
  /// instead of flattening the tree like `preOrder`.
  public func first(where predicate: (ElementNode) -> Bool) -> ElementNode? {
    if predicate(self) { return self }
    for child in children {
      if let found = child.first(where: predicate) { return found }
    }
    return nil
  }

  /// Whether it's the same element to a user as `parent`, the node it's nested in: named, with the
  /// same role, identifier and label. SwiftUI nests each alert button in such a twin on iOS 27; the
  /// tree keeps both because the driver's queries see both, but agents and selectors see one (D21).
  public func isTwin(of parent: ElementNode) -> Bool {
    (identifier != nil || label != nil) && role == parent.role
      && identifier == parent.identifier && label == parent.label
  }

  /// Whether it only repeats the name of `parent`, the node it's nested in: a static text without an
  /// identifier whose label (else text) is one of the parent's names, as SwiftUI puts a button's
  /// title inside it. Agents and selectors count it once, as the parent (D21).
  public func repeatsName(of parent: ElementNode) -> Bool {
    guard role == .staticText, identifier == nil,
      let name = [label, text].lazy.compactMap(\.self).first(where: { !$0.isEmpty })
    else { return false }
    return [parent.label, parent.text, parent.identifier].contains(name)
  }

  /// The node with `ref` and the nodes from it up to this one, nearest first; `nil` when it isn't
  /// in this subtree.
  fileprivate func path(to ref: ElementRef) -> [ElementNode]? {
    if self.ref == ref { return [self] }
    for child in children {
      if var path = child.path(to: ref) {
        path.append(self)
        return path
      }
    }
    return nil
  }

  func sameContent(as other: ElementNode, ignoringLayout: Bool = false) -> Bool {
    if ignoringLayout, role == .keyboard { return other.role == .keyboard }
    return role == other.role && nativeType == other.nativeType && identifier == other.identifier
      && label == other.label && text == other.text && value == other.value
      && placeholder == other.placeholder && (ignoringLayout || frame == other.frame)
      && traits == other.traits && children.count == other.children.count
      && zip(children, other.children).allSatisfy {
        $0.sameContent(as: $1, ignoringLayout: ignoringLayout)
      }
  }
}
