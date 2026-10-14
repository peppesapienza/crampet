import CrampetPrimitives
import Foundation

/// What one element of a snapshot is and where it sits, captured when it's acted on: the record
/// `InteractionTrace` keeps of each action's target, from which synthesis picks selectors
/// (docs/05-device-layer.md §1.2).
///
/// Only what describes the element on screen is in it: no ref, generation or time, nor state that
/// changes between two snapshots of the same screen (traits) or that a selector can't name
/// (`nativeType`, `placeholder`). So the same element on an unchanged screen always has an equal
/// fingerprint, and two look-alikes (an "Edit" button in each of two cells) differ by frame and
/// ancestry. Equality is exact: whether an element that moved is still "the same" is the
/// consumer's call, as `SessionRefs` decides with its drift tolerance.
public struct ElementFingerprint: Codable, Sendable, Hashable {
  /// One element the fingerprinted one is nested in.
  public struct Ancestor: Codable, Sendable, Hashable {
    public let role: Role
    public let identifier: String?
    public let label: String?
    public let text: String?

    public init(role: Role, identifier: String? = nil, label: String? = nil, text: String? = nil) {
      self.role = role
      self.identifier = identifier
      self.label = label
      self.text = text
    }
  }

  public let role: Role
  public let identifier: String?
  public let label: String?
  public let text: String?
  public let value: String?
  /// Points, screen coordinates, as captured.
  public let frame: Rect
  /// Whether it's on a system surface (an alert, a prompt, the keyboard) rather than in the app.
  public let isSystem: Bool
  /// The elements it's nested in, nearest first: up to the application, which is left out, or to
  /// the system surface's root. An element nested in its twin is that twin (D21), as selectors
  /// count it: the outer one.
  public let ancestry: [Ancestor]

  public init(
    role: Role, identifier: String? = nil, label: String? = nil, text: String? = nil,
    value: String? = nil, frame: Rect, isSystem: Bool = false, ancestry: [Ancestor] = []
  ) {
    self.role = role
    self.identifier = identifier
    self.label = label
    self.text = text
    self.value = value
    self.frame = frame
    self.isSystem = isSystem
    self.ancestry = ancestry
  }
}

extension ElementFingerprint {
  /// The fingerprint of `path[0]`, given `path`: the node and those it's nested in, nearest first.
  init(path: [ElementNode], isSystem: Bool) {
    // A node nested in its twin is one element with it, counted as the outer one (D21).
    let nodes =
      zip(path, path.dropFirst()).filter { node, parent in !node.isTwin(of: parent) }.map(\.0)
      + path.suffix(1)
    let node = nodes[0]
    self.init(
      role: node.role, identifier: node.identifier, label: node.label, text: node.text,
      value: node.value, frame: node.frame, isSystem: isSystem,
      ancestry: nodes.dropFirst().map(Ancestor.init))
  }
}

extension ElementFingerprint.Ancestor {
  init(_ node: ElementNode) {
    self.init(role: node.role, identifier: node.identifier, label: node.label, text: node.text)
  }
}
