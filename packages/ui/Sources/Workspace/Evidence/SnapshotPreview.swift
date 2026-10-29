import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPrimitives

/// A snapshot as the Evidence tab draws it: every element at its frame, in tree order, with the
/// one a step matched, or those nearest to what it missed, marked.
public struct SnapshotPreview: Hashable, Sendable {
  public enum Mark: Hashable, Sendable {
    /// What the step's selector found.
    case matched
    /// Close to what a failed step's selector looked for (`SelectorMatcher.nearest`).
    case nearest
  }

  public struct Element: Identifiable, Hashable, Sendable {
    public let id: String
    public let role: Role
    /// `button "Delete card"`, as the tree lists it.
    public let title: String
    /// Its label, else its text, else its identifier.
    public let name: String?
    public let identifier: String?
    /// Points, as the snapshot's `screen`.
    public let frame: Rect
    /// From 0 under the application, or under the system surface it's in.
    public let depth: Int
    /// On a system surface (an alert, the keyboard), drawn over the app.
    public let isSystem: Bool
    /// A key of the keyboard, which its name alone says (`"7"`, `"Delete"`).
    public let isKey: Bool
    public let mark: Mark?
  }

  public let screen: Size
  public let elements: [Element]

  /// - Parameter step: the step the snapshot is of; its element is marked when it's found.
  public init(_ snapshot: Snapshot, step: Step?) {
    let matcher = SelectorMatcher.withoutVariables
    var marks: [ElementRef: Mark] = [:]
    if let step {
      let match =
        if let target = step.action.target {
          (try? matcher.match(target, in: snapshot))?.match
        } else {
          step.lookedFor.flatMap { try? matcher.match($0, in: snapshot) }
        }
      if case .one(let node) = match { marks[node.ref] = .matched }
    }
    self.init(snapshot, marks: marks)
  }

  /// Where a step stopped: the elements nearest to what it looked for marked.
  init(_ snapshot: Snapshot, nearest: [SelectorMatcher.Candidate]) {
    self.init(
      snapshot,
      marks: Dictionary(
        nearest.map { ($0.node.ref, Mark.nearest) }, uniquingKeysWith: { first, _ in first }))
  }

  private init(_ snapshot: Snapshot, marks: [ElementRef: Mark]) {
    screen = snapshot.screen
    elements =
      snapshot.root.children.flatMap {
        $0.elements(depth: 0, isSystem: false, isKey: false, marks: marks)
      }
      + snapshot.system.flatMap {
        $0.elements(depth: 0, isSystem: true, isKey: false, marks: marks)
      }
  }

  /// The elements one has that the other doesn't, by role and name, in tree order: what changed
  /// between a green run's screen and a failing one's.
  public func changes(since green: SnapshotPreview) -> (removed: [Element], added: [Element]) {
    let before = Set(green.elements.map(\.title))
    let after = Set(elements.map(\.title))
    return (
      green.elements.filter { !after.contains($0.title) },
      elements.filter { !before.contains($0.title) }
    )
  }
}

extension SelectorMatcher {
  /// For a reader without the run's values: a selector with a variable matches nothing.
  static let withoutVariables = SelectorMatcher { variable in
    throw CrampetError(code: .invalidArguments, message: "No value for \(variable)")
  }
}

extension Step {
  /// What the step looks for, for one that finds an element; an alert's button by its label.
  var lookedFor: ElementSelector? {
    if let selector = action.selector { return selector }
    guard case .handleAlert(.tap(let button)) = action else { return nil }
    return try? ElementSelector(role: .button, label: .equals(Template(literal: button)))
  }
}

extension ElementNode {
  /// Its label, else its text, else its identifier.
  var name: String? { label ?? text ?? identifier }

  /// `button "Delete card"`: how the Evidence tab names an element.
  var title: String {
    [role.rawValue, name.map { "\"\($0)\"" }].compactMap(\.self).joined(separator: " ")
  }

  fileprivate func elements(
    depth: Int, isSystem: Bool, isKey: Bool, marks: [ElementRef: SnapshotPreview.Mark]
  ) -> [SnapshotPreview.Element] {
    let own = SnapshotPreview.Element(
      id: ref.rawValue, role: role, title: title, name: name, identifier: identifier,
      frame: frame, depth: depth, isSystem: isSystem, isKey: isKey, mark: marks[ref])
    return [own]
      + children.flatMap {
        $0.elements(
          depth: depth + 1, isSystem: isSystem, isKey: isKey || role == .keyboard, marks: marks)
      }
  }
}
