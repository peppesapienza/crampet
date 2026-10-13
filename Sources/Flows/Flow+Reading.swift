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
    self = try Self.read(yaml: yaml, source: source).flow
  }

  /// `init(yaml:source:)`, also returning the file's node tree, to locate problems found later
  /// (`unresolvedCalls`).
  static func read(yaml: String, source: String?) throws -> (flow: Flow, root: Node) {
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
      return (try YAMLDecoder().decode(Flow.self, from: root), root)
    } catch let error as ReadError {
      throw error.crampetError(in: root, source: source)
    } catch let error as DecodingError {
      throw ReadError(error).crampetError(in: root, source: source)
    }
  }

  /// A `FLOW_INVALID` for each `runFlow` step calling an id that `exists` rejects, located in the
  /// file's node tree `root` (from `read(yaml:source:)`) as a reading error is.
  func unresolvedCalls(
    in root: Node, source: String, exists: (FlowID) -> Bool
  ) -> [CrampetError] {
    steps.enumerated().compactMap { index, step in
      guard case .runFlow(let call) = step.action, !exists(call.ref) else { return nil }
      let path: [any CodingKey] = [
        CodingKeys.steps, IndexKey(index), Step.Action.Kind.runFlow, Step.RunFlow.CodingKeys.ref,
      ]
      return ReadError(at: path, "`runFlow` calls `\(call.ref)`, and no flow has that id")
        .crampetError(in: root, source: source)
    }
  }
}

/// An index into a list, in a coding path.
private struct IndexKey: CodingKey {
  let index: Int
  var intValue: Int? { index }
  var stringValue: String { "\(index)" }

  init(_ index: Int) { self.index = index }
  init?(stringValue: String) { nil }
  init(intValue: Int) { self.init(intValue) }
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
    case .scalar where null != nil: "nothing"
    case .scalar(let scalar): "text `\(scalar.string)`"
    case .mapping: "a mapping"
    case .sequence: "a list"
    case .alias: "an alias"
    }
  }
}
