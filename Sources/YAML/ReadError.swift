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

    init(key: String) {
      self.key = key
      index = nil
    }
  }

  let path: [PathComponent]
  /// Whether it's about the last key of `path` (an unknown key), not its value.
  let isAboutKey: Bool
  /// Whether it's a key the format has but this Crampet doesn't read yet: the format gives the
  /// hint.
  let isUnsupported: Bool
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

  public init(at path: [any CodingKey], expected: String) {
    self.init(path: path, message: "", expected: expected)
  }

  /// A key at the end of `path` that the format has but this Crampet doesn't read yet.
  static func unsupported(at path: [any CodingKey]) -> Self {
    Self(
      path: path, message: "`\(path.last?.stringValue ?? "")` isn't supported yet",
      isAboutKey: true, isUnsupported: true)
  }

  private init(
    path: [any CodingKey] = [], message: String, hint: String? = nil, isAboutKey: Bool = false,
    isUnsupported: Bool = false, expected: String? = nil, mark: Mark? = nil
  ) {
    self.path = path.map(PathComponent.init)
    self.isAboutKey = isAboutKey
    self.isUnsupported = isUnsupported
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

  func crampetError(in root: Node?, format: YAMLFormat, source: String?) -> CrampetError {
    let (key, value) = root?.descendant(at: path) ?? (nil, nil)
    var location = source ?? format.name
    if let mark = mark ?? (isAboutKey ? key : value)?.mark {
      location += ":\(mark.line):\(mark.column)"
    }
    let item = root.flatMap { itemName(in: $0, format.namedItems) }.map { "\($0): " } ?? ""
    let message = expected.map { "Expected \($0), found \(value?.kind ?? "nothing")" } ?? message
    let hint = hint ?? (isUnsupported ? format.unsupportedHint : nil)
    return CrampetError(
      code: format.errorCode, message: "\(location): \(item)\(message)", hint: hint)
  }

  /// The name of the item the error is in (`step s3`), if any.
  private func itemName(in root: Node, _ items: YAMLFormat.NamedItems?) -> String? {
    guard let items, path.count >= 2, path[0].key == items.list else { return nil }
    let item = root.descendant(at: path.prefix(2)).value
    return item.descendant(at: [PathComponent(key: items.key)]).value.string.map {
      "\(items.noun) \($0)"
    }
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
