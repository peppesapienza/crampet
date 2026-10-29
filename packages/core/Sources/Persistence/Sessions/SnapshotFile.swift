import CrampetDevice
import CrampetPrimitives
import Foundation

/// A snapshot as an evidence file (D65): its trees flattened in preorder, one element per line,
/// each naming its parent, so a diff against another run's file shows the elements that changed.
struct SnapshotFile: Decodable {
  struct Element: Codable {
    let ref: ElementRef
    /// None at the top of a tree.
    let parent: ElementRef?
    let role: Role
    let nativeType: String
    let identifier: String?
    let label: String?
    let text: String?
    let value: String?
    let placeholder: String?
    let frame: Rect
    /// None when only `enabled`, as most elements are.
    let traits: ElementNode.Traits?
  }

  let appID: String
  let generation: Int
  let screen: Size
  let takenAt: Date
  /// The app's tree: the first is its root.
  let elements: [Element]
  /// Alerts, the keyboard: each element without a parent starts one.
  let system: [Element]

  init(_ snapshot: Snapshot) {
    appID = snapshot.appID
    generation = snapshot.generation
    screen = snapshot.screen
    takenAt = snapshot.takenAt
    elements = snapshot.root.flattened(under: nil)
    system = snapshot.system.flatMap { $0.flattened(under: nil) }
  }

  /// The JSON with each element on its own line. Always `JSONEncoder.sessionFiles`: a pretty
  /// encoder would break the lines.
  func data() throws -> Data {
    struct Header: Encodable {
      let appID: String
      let generation: Int
      let screen: Size
      let takenAt: Date
    }
    let encoder = JSONEncoder.sessionFiles
    func line(_ value: some Encodable) throws -> String {
      String(decoding: try encoder.encode(value), as: UTF8.self)
    }
    func list(_ elements: [Element]) throws -> String {
      try elements.isEmpty ? "[]" : "[\n\(elements.map(line).joined(separator: ",\n"))\n]"
    }
    // The header's closing brace is dropped: the element lists go before it.
    let header = try line(
      Header(appID: appID, generation: generation, screen: screen, takenAt: takenAt)
    ).dropLast()
    return Data(
      try "\(header),\"elements\":\(list(elements)),\"system\":\(list(system))}\n".utf8)
  }

  /// The snapshot, its trees rebuilt from the parents.
  var snapshot: Snapshot {
    get throws {
      let roots = elements.trees
      guard roots.count == 1, let root = roots.first else {
        throw DecodingError.dataCorrupted(
          .init(codingPath: [], debugDescription: "\(roots.count) app trees instead of one"))
      }
      return Snapshot(
        generation: generation, appID: appID, root: root, system: system.trees, screen: screen,
        takenAt: takenAt)
    }
  }
}

extension SnapshotFile.Element {
  init(_ node: ElementNode, parent: ElementRef?) {
    ref = node.ref
    self.parent = parent
    role = node.role
    nativeType = node.nativeType
    identifier = node.identifier
    label = node.label
    text = node.text
    value = node.value
    placeholder = node.placeholder
    frame = node.frame
    traits = node.traits == .enabled ? nil : node.traits
  }
}

extension ElementNode {
  /// This node and its descendants in preorder.
  fileprivate func flattened(under parent: ElementRef?) -> [SnapshotFile.Element] {
    [SnapshotFile.Element(self, parent: parent)] + children.flatMap { $0.flattened(under: ref) }
  }
}

extension [SnapshotFile.Element] {
  /// The trees these make, in order: an element whose parent isn't here is dropped.
  fileprivate var trees: [ElementNode] {
    let children = Dictionary(grouping: self, by: \.parent)
    func node(_ element: SnapshotFile.Element) -> ElementNode {
      ElementNode(
        ref: element.ref, role: element.role, nativeType: element.nativeType,
        identifier: element.identifier, label: element.label, text: element.text,
        value: element.value, placeholder: element.placeholder, frame: element.frame,
        traits: element.traits ?? .enabled, children: children[element.ref, default: []].map(node))
    }
    return children[nil, default: []].map(node)
  }
}
