import CrampetDevice
import CrampetDriver
import CrampetPrimitives
import Foundation

extension Snapshot {
  /// Normalises the driver's raw tree (docs/device-layer/snapshot-normalisation.md). Refs are numbered `e1…` in
  /// pre-order, the app's tree first, then the system surfaces. The tree keeps every node; the
  /// agent view does the pruning.
  init(_ raw: RawSnapshot, generation: Int, appID: String, takenAt: Date) {
    var numbering = RefNumbering()
    let root = ElementNode(raw.app, enclosing: nil, numbering: &numbering)
    let system = raw.system.map { ElementNode($0, enclosing: nil, numbering: &numbering) }
    self.init(
      generation: generation, appID: appID, root: root, system: system,
      screen: raw.screen, takenAt: takenAt)
  }
}

/// Hands out `e1`, `e2`… in the order nodes are visited.
private struct RefNumbering {
  private var last = 0

  mutating func next() -> ElementRef {
    last += 1
    return ElementRef(last)
  }
}

/// The nearest ancestor that isn't a plain container: what a node's role can depend on.
private struct Enclosing {
  let role: Role
  let frame: Rect
}

extension ElementNode {
  fileprivate init(_ raw: RawSnapshot.Node, enclosing: Enclosing?, numbering: inout RefNumbering) {
    let role = Role(raw, enclosing: enclosing)

    var traits: ElementNode.Traits = []
    if raw.isEnabled { traits.insert(.enabled) }
    if raw.isSelected { traits.insert(.selected) }
    if raw.hasFocus { traits.insert(.focused) }
    if [.list, .scrollView, .webView].contains(role) { traits.insert(.scrollable) }
    // UIKit and SwiftUI name the bar's back button `BackButton`; its Cancel and Done have other ids.
    // It always has a label (the previous title, or "Back"). After a pop, iOS 27 leaves one without
    // a label in the root screen's bar for about a second, animations off too (measured
    // 2026-11-14): not a way back.
    if role == .button, enclosing?.role == .navigationBar, raw.identifier == "BackButton",
      raw.label.nonEmpty != nil
    {
      traits.insert(.goesBack)
    }

    let ref = numbering.next()
    let childEnclosing = role == .container ? enclosing : Enclosing(role: role, frame: raw.frame)
    var children: [ElementNode] = []
    for child in raw.children {
      children.append(ElementNode(child, enclosing: childEnclosing, numbering: &numbering))
    }
    self.init(
      ref: ref, role: role, nativeType: raw.elementType.rawValue,
      identifier: raw.identifier.nonEmpty, label: raw.label.nonEmpty,
      // Static text carries its text in the label; other elements in the title, if anywhere.
      text: raw.title.nonEmpty ?? (role == .staticText ? raw.label.nonEmpty : nil),
      value: raw.value.nonEmpty, placeholder: raw.placeholder.nonEmpty,
      frame: raw.frame, traits: traits, children: children)
  }
}

extension Role {
  /// The role from the element type, corrected where iOS reports a generic type:
  /// - a button in a tab bar is a `tab`;
  /// - a scroll indicator is an `other` (iOS has no scroll-bar type): labelled, no identifier,
  ///   at most 32 pt thick, along the trailing (or bottom) edge of the list or scroll view it's
  ///   in and at least half its length (the rest is under the bars). Its label is localised
  ///   ("Vertical scroll bar, 3 pages"), so the shape decides, not the text.
  fileprivate init(_ raw: RawSnapshot.Node, enclosing: Enclosing?) {
    let role = Role(raw.elementType)
    guard let enclosing else {
      self = role
      return
    }
    switch (role, enclosing.role) {
    case (.button, .tabBar):
      self = .tab
    case (.container, .list), (.container, .scrollView):
      let (frame, area) = (raw.frame, enclosing.frame)
      let vertical =
        frame.width <= 32 && frame.height >= area.height / 2 && area.maxX - frame.maxX <= 8
      let horizontal =
        frame.height <= 32 && frame.width >= area.width / 2 && area.maxY - frame.maxY <= 8
      let isIndicator =
        raw.label.nonEmpty != nil && raw.identifier.nonEmpty == nil
        && !raw.children.contains(where: \.isNamedTree)  // unlike a section index (A–Z)
        && (vertical || horizontal)
      self = isIndicator ? .scrollBar : .container
    default:
      self = role
    }
  }
}

extension RawSnapshot.Node {
  /// Whether it or anything inside has an identifier or label.
  fileprivate var isNamedTree: Bool {
    identifier.nonEmpty != nil || label.nonEmpty != nil || children.contains(where: \.isNamedTree)
  }
}

extension String? {
  /// `nil` for an empty string too: XCTest reports missing attributes as "".
  fileprivate var nonEmpty: String? {
    guard let self, !self.isEmpty else { return nil }
    return self
  }
}
