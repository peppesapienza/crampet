import CrampetPrimitives
import Yams

/// A problem at a place in a YAML file, named by its coding path until the file's node tree
/// turns that into a line, a column and, for a named item, its name (`YAMLFormat.decode`).
public struct ReadError: Error {
  /// A key of a mapping, or an index into a list.
  struct PathComponent: Sendable {
    let key: String
    let index: Int?

    init(_ key: any CodingKey) {
      self.key = key.stringValue
      index = key.intValue
    }
  }

  let path: [PathComponent]
  /// Whether it's about the last key of `path` (an unknown key), not its value.
  let isAboutKey: Bool
  let message: String
  let hint: String?
  /// What the value should have been: the message then says what it is.
  let expected: String?
  /// Where a YAML syntax error is, which has no coding path.
  let mark: Mark?

  public init(
    at path: [any CodingKey], _ message: String, hint: String? = nil, isAboutKey: Bool = false
  ) {
    self.init(path: path, message: message, hint: hint, isAboutKey: isAboutKey)
  }

  init(at path: [any CodingKey], expected: String) {
    self.init(path: path, message: "", expected: expected)
  }

  private init(
    path: [any CodingKey] = [], message: String, hint: String? = nil, isAboutKey: Bool = false,
    expected: String? = nil, mark: Mark? = nil
  ) {
    self.path = path.map(PathComponent.init)
    self.isAboutKey = isAboutKey
    self.message = message
    self.hint = hint
    self.expected = expected
    self.mark = mark
  }

  init(_ error: YamlError) {
    switch error {
    case .scanner(_, let problem, let mark, _), .parser(_, let problem, let mark, _),
      .composer(_, let problem, let mark, _):
      self.init(message: "This isn't valid YAML: \(problem)", mark: mark)
    case .duplicatedKeysInMapping(let duplicates, let context):
      self.init(
        message: "`\(duplicates.joined(separator: "`, `"))` appears twice in the same mapping",
        mark: context.mark)
    default:
      self.init(message: "This isn't valid YAML: \(error)")
    }
  }

  init(_ error: DecodingError) {
    switch error {
    case .keyNotFound(let key, let context):
      self.init(at: context.codingPath, "`\(key.stringValue)` is missing")
    case .typeMismatch(let type, let context):
      self.init(at: context.codingPath, expected: Self.describe(type))
    case .valueNotFound(_, let context), .dataCorrupted(let context):
      self.init(at: context.codingPath, context.debugDescription)
    @unknown default:
      self.init(message: "\(error)")
    }
  }

  private static func describe(_ type: Any.Type) -> String {
    switch type {
    case is Node.Mapping.Type: "a mapping"
    case is Node.Sequence.Type: "a list"
    case is Node.Scalar.Type, is String.Type: "text"
    case is Int.Type: "a whole number"
    case is Double.Type: "a number"
    default: "\(type)"
    }
  }

  /// Runs `body`, placing a `CrampetError` it throws (a broken invariant) at `path`.
  static func locating<T>(at path: [any CodingKey], _ body: () throws -> T) throws -> T {
    do {
      return try body()
    } catch let error as CrampetError {
      throw ReadError(at: path, error.message, hint: error.hint)
    }
  }

  /// - Parameter byPointer: Locate it by JSON Pointer, for a file built from a `YAMLValue`, which
  ///   has no lines.
  func crampetError(
    in root: Node?, format: YAMLFormat, source: String?, byPointer: Bool = false
  ) -> CrampetError {
    let (key, value) = root?.descendant(at: path) ?? (nil, nil)
    let items = format.namedItems
    let item = root.flatMap { itemName(in: $0, items) }
    var location = source ?? format.name
    if byPointer {
      if !path.isEmpty { location += " at " + pointer(item: item, items) }
    } else if let mark = mark ?? (isAboutKey ? key : value)?.mark {
      location += ":\(mark.line):\(mark.column)"
    }
    // A pointer already names the item.
    let prefix = if let item, let items, !byPointer { "\(items.noun) \(item): " } else { "" }
    let message = expected.map { "Expected \($0), found \(value?.kind ?? "nothing")" } ?? message
    return CrampetError(
      code: format.errorCode, message: "\(location): \(prefix)\(message)", hint: hint)
  }

  /// The name of the item the error is in (`s3` for `step s3`), if any.
  private func itemName(in root: Node, _ items: YAMLFormat.NamedItems?) -> String? {
    guard let items, path.count >= 2, path[0].key == items.list else { return nil }
    let item = root.descendant(at: path.prefix(2)).value
    return item.descendant(at: [PathComponent(AnyKey(items.key))]).value.string
  }

  /// `path` as a JSON Pointer (RFC 6901), with a named item's index replaced by its key, as a
  /// flow patch addresses it: `/steps/{id=s4}/tapOn`.
  private func pointer(item: String?, _ items: YAMLFormat.NamedItems?) -> String {
    path.enumerated().map { offset, component in
      if offset == 1, let item, let items {
        return "/{\(items.key)=\(item)}"
      }
      let token = component.index.map(String.init) ?? component.key
      return "/" + token.replacing("~", with: "~0").replacing("/", with: "~1")
    }.joined()
  }
}

extension Node {
  /// The node at `path`, or the deepest one on it that exists, and the key it's under.
  fileprivate func descendant(at path: some Collection<ReadError.PathComponent>) -> (
    key: Node?, value: Node
  ) {
    var (key, value): (Node?, Node) = (nil, self)
    for component in path {
      switch value {
      case .sequence(let items):
        guard let index = component.index, items.indices.contains(index) else {
          return (key, value)
        }
        (key, value) = (nil, items[index])
      case .mapping(let pairs):
        guard let pair = pairs.first(where: { $0.key.string == component.key }) else {
          return (key, value)
        }
        (key, value) = (pair.key, pair.value)
      case .scalar, .alias:
        return (key, value)
      }
    }
    return (key, value)
  }

  fileprivate var kind: String {
    switch self {
    case .scalar where null != nil: "nothing"
    case .scalar(let scalar): "text `\(scalar.string)`"
    case .mapping: "a mapping"
    case .sequence: "a list"
    case .alias: "an alias"
    }
  }
}
