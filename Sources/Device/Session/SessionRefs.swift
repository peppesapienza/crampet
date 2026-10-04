import CrampetPrimitives
import Foundation

/// Hands out a session's refs (`e12`).
///
/// An app element keeps its ref from one screen to the next while it's unmistakably the same
/// element: its identity query is unique without an index, and its centre is within `maxDrift`
/// points of where it was. That lets an agent batch actions on elements an earlier action didn't
/// touch (fill the email, then the password). Anything else gets a new number, and numbers are
/// never reused, so a ref from an older screen names the same element or is rejected as stale.
struct SessionRefs {
  /// Where each kept identity was on the last committed screen.
  struct Memory {
    fileprivate var seen: [ElementQuery: (ref: ElementRef, center: Point)] = [:]
    /// The first number the next screen may hand out.
    fileprivate var next = 1
  }

  /// Matches the driver's default tolerance for `TARGET_MOVED`.
  let maxDrift: Double
  private var committed = Memory()

  init(maxDrift: Double = 24) {
    self.maxDrift = maxDrift
  }

  /// `snapshot` with session refs, compared against the last committed screen, and what to
  /// remember if it becomes the screen refs resolve against. Snapshots that aren't committed (the
  /// polls while a screen settles) use no numbers up.
  func number(_ snapshot: Snapshot) -> (Snapshot, Memory) {
    var memory = Memory(next: committed.next)
    var used: Set<ElementRef> = []
    func fresh() -> ElementRef {
      defer { memory.next += 1 }
      return ElementRef(memory.next)
    }
    let root = snapshot.root.renumbered { node in
      let identity = snapshot.query(for: node).flatMap { $0.index == nil ? $0 : nil }
      let center = node.frame.center
      if let identity, let seen = committed.seen[identity], !used.contains(seen.ref),
        seen.center.distance(to: center) <= maxDrift
      {
        memory.seen[identity] = (seen.ref, center)
        used.insert(seen.ref)
        return seen.ref
      }
      let ref = fresh()
      if let identity { memory.seen[identity] = (ref, center) }
      return ref
    }
    let system = snapshot.system.map { $0.renumbered { _ in fresh() } }
    let numbered = Snapshot(
      generation: snapshot.generation, appID: snapshot.appID, root: root, system: system,
      screen: snapshot.screen, takenAt: snapshot.takenAt)
    return (numbered, memory)
  }

  /// Makes `memory` the screen the next snapshot is compared against.
  mutating func commit(_ memory: Memory) {
    // Never move `next` backwards, even if screens were committed out of order.
    var memory = memory
    memory.next = max(memory.next, committed.next)
    committed = memory
  }

}

extension ElementNode {
  /// The same tree with refs from `ref`, called parents first.
  func renumbered(_ ref: (ElementNode) -> ElementRef) -> ElementNode {
    let own = ref(self)
    return ElementNode(
      ref: own, role: role, nativeType: nativeType, identifier: identifier, label: label,
      text: text, value: value, placeholder: placeholder, frame: frame, traits: traits,
      children: children.map { $0.renumbered(ref) })
  }
}

extension Point {
  fileprivate func distance(to other: Point) -> Double {
    ((x - other.x) * (x - other.x) + (y - other.y) * (y - other.y)).squareRoot()
  }
}
