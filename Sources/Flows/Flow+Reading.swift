import CrampetPrimitives
import Yams

extension Flow {
  /// Reads a flow file, strictly (D17): unknown keys and actions, values of the wrong kind and
  /// broken invariants are errors, located by file, line, column and step id.
  ///
  /// Each type reads its own part of the file (its `Decodable` conformance); this composes the
  /// file, decodes it and locates any error in it.
  ///
  /// - Parameter source: The file's path, for error messages.
  /// - Throws: `FLOW_INVALID`.
  public init(yaml: String, source: String? = nil) throws {
    let root: Node
    do {
      guard let node = try Yams.compose(yaml: yaml) else {
        throw ReadError(at: [], "The flow file is empty").crampetError(in: nil, source: source)
      }
      root = node
    } catch let error as YamlError {
      throw ReadError(error).crampetError(in: nil, source: source)
    }
    do {
      self = try YAMLDecoder().decode(Flow.self, from: root)
    } catch let error as ReadError {
      throw error.crampetError(in: root, source: source)
    } catch let error as DecodingError {
      throw ReadError(error).crampetError(in: root, source: source)
    }
  }
}

// MARK: - Errors

/// A problem at a place in the flow file, named by its coding path until the file's node tree
/// turns that into a line, a column and a step id.
struct ReadError: Error {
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

  init(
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

  /// Runs `body`, placing a `FLOW_INVALID` it throws at `path`.
  static func locating<T>(at path: [any CodingKey], _ body: () throws -> T) throws -> T {
    do {
      return try body()
    } catch let error as CrampetError where error.code == .flowInvalid {
      throw ReadError(at: path, error.message, hint: error.hint)
    }
  }

  func crampetError(in root: Node?, source: String?) -> CrampetError {
    let (key, value) = root?.descendant(at: path) ?? (nil, nil)
    var location = source ?? "flow"
    if let mark = mark ?? (isAboutKey ? key : value)?.mark {
      location += ":\(mark.line):\(mark.column)"
    }
    let step = root.flatMap(stepID).map { "step \($0): " } ?? ""
    let message = expected.map { "Expected \($0), found \(value?.kind ?? "nothing")" } ?? message
    return CrampetError(code: .flowInvalid, message: "\(location): \(step)\(message)", hint: hint)
  }

  /// The id of the step the error is in, if any.
  private func stepID(in root: Node) -> String? {
    guard path.count >= 2, path[0].key == Flow.CodingKeys.steps.stringValue else { return nil }
    let step = root.descendant(at: path.prefix(2)).value
    return step.descendant(at: [PathComponent(Step.CodingKeys.id)]).value.string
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
    case .scalar(let scalar): "text `\(scalar.string)`"
    case .mapping: "a mapping"
    case .sequence: "a list"
    case .alias: "an alias"
    }
  }
}

// MARK: - Reading helpers

/// Any key of a mapping.
struct AnyKey: CodingKey {
  let stringValue: String
  var intValue: Int? { nil }

  init(_ stringValue: String) { self.stringValue = stringValue }
  init(stringValue: String) { self.init(stringValue) }
  init?(intValue: Int) { nil }
}

extension CaseIterable where Self: CodingKey {
  static var stringValues: [String] { allCases.map(\.stringValue) }
}

extension Decoder {
  /// The mapping, keyed by `Keys`. Any key not in `Keys` or `others` is an error, with a clearer
  /// one for keys the format has but M1 doesn't read yet (`later`).
  ///
  /// - Parameter what: How errors name the mapping, e.g. "a step".
  func strictContainer<Keys: CodingKey & CaseIterable>(
    keyedBy keys: Keys.Type, _ what: String, also others: [String] = [], later: [String] = []
  ) throws -> KeyedDecodingContainer<Keys> {
    try refuseKeys(except: Keys.stringValues + others, in: what, later: later)
    return try container(keyedBy: keys)
  }

  /// Checks that the value is a mapping with no keys but `keys`.
  func refuseKeys(except keys: [String], in what: String, later: [String] = []) throws {
    let mapping: KeyedDecodingContainer<AnyKey>
    do {
      mapping = try container(keyedBy: AnyKey.self)
    } catch DecodingError.typeMismatch {
      throw ReadError(at: codingPath, expected: "a mapping for \(what)")
    }
    for key in mapping.allKeys where !keys.contains(key.stringValue) {
      let path = codingPath + [key]
      if later.contains(key.stringValue) {
        throw ReadError(
          at: path, "`\(key.stringValue)` isn't supported yet",
          hint: "M1 reads the core of the flow format (D13, docs/04-flow-format.md)",
          isAboutKey: true)
      }
      let expected = keys.isEmpty ? "no keys" : "`\(keys.joined(separator: "`, `"))`"
      throw ReadError(
        at: path, "Unknown key `\(key.stringValue)` in \(what)", hint: "Expected \(expected)",
        isAboutKey: true)
    }
  }

  /// Runs `body`, placing a `FLOW_INVALID` it throws (a broken invariant) at this value.
  func checking<T>(_ body: () throws -> T) throws -> T {
    try ReadError.locating(at: codingPath, body)
  }
}

extension KeyedDecodingContainer {
  /// `true` or `false`; YAML 1.1's other booleans (`yes`, `on`…) are errors (D17).
  func decodeFlagIfPresent(forKey key: Key) throws -> Bool? {
    switch try decodeIfPresent(String.self, forKey: key) {
    case nil: return nil
    case "true": return true
    case "false": return false
    case let other?:
      throw ReadError(at: codingPath + [key], "Expected `true` or `false`, found `\(other)`")
    }
  }

  /// A keyword such as a role or a mode; anything else is an error listing the valid ones.
  func decodeKeyword<Value: RawRepresentable & CaseIterable>(
    _ type: Value.Type, forKey key: Key, _ what: String
  ) throws -> Value where Value.RawValue == String {
    try Value(keyword: decode(String.self, forKey: key), what, at: codingPath + [key])
  }

  func decodeKeywordIfPresent<Value: RawRepresentable & CaseIterable>(
    _ type: Value.Type, forKey key: Key, _ what: String
  ) throws -> Value? where Value.RawValue == String {
    try contains(key) ? decodeKeyword(type, forKey: key, what) : nil
  }

  /// Runs `body`, placing a `FLOW_INVALID` it throws at the value of `key`.
  func checking<T>(_ key: Key, _ body: () throws -> T) throws -> T {
    try ReadError.locating(at: codingPath + [key], body)
  }
}

extension RawRepresentable where Self: CaseIterable, RawValue == String {
  /// The keyword `word`, else an error at `path` listing the valid ones.
  init(keyword word: String, _ what: String, at path: [any CodingKey], isKey: Bool = false)
    throws
  {
    guard let value = Self(rawValue: word) else {
      throw ReadError(
        at: path, "`\(word)` isn't a \(what)",
        hint: "Use one of: \(Self.allCases.map(\.rawValue).joined(separator: ", "))",
        isAboutKey: isKey)
    }
    self = value
  }
}
