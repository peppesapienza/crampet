import CrampetPrimitives
import CrampetYAML

/// An edit to a flow, as authoring reviews and heal proposals express one: an RFC 6902 JSON Patch
/// over the flow file's data, with steps addressed by id (docs/04-flow-format.md, Versioning &
/// patches). It carries no version: whoever keeps one keeps its base flow's canonical text, and it's
/// stale once the flow's `yaml` differs (D23).
public struct FlowPatch: Hashable, Sendable {
  public let operations: [Operation]

  public init(_ operations: [Operation]) { self.operations = operations }
}

extension FlowPatch {
  /// One RFC 6902 operation; its values are the flow file's data, as JSON.
  public enum Operation: Hashable, Sendable {
    /// Sets a key, or inserts into a list before the item `path` names (`-`: at the end).
    case add(Pointer, YAMLValue)
    case remove(Pointer)
    case replace(Pointer, YAMLValue)
    case move(from: Pointer, to: Pointer)
    case copy(from: Pointer, to: Pointer)
    /// Applies only if `path` holds the value (numbers compare by value).
    case test(Pointer, YAMLValue)

    /// What it changes or tests.
    public var path: Pointer {
      switch self {
      case .add(let path, _), .remove(let path), .replace(let path, _), .test(let path, _): path
      case .move(_, let path), .copy(_, let path): path
      }
    }

    /// Where `move` and `copy` take their value from.
    public var from: Pointer? {
      switch self {
      case .move(let from, _), .copy(let from, _): from
      case .add, .remove, .replace, .test: nil
      }
    }

    /// Its `op` in JSON.
    var name: String {
      switch self {
      case .add: "add"
      case .remove: "remove"
      case .replace: "replace"
      case .move: "move"
      case .copy: "copy"
      case .test: "test"
      }
    }
  }
}

extension FlowPatch.Operation: CustomStringConvertible {
  /// `replace /steps/{id=s4}/tapOn/selector`, `move /steps/{id=s5} to /steps/{id=s2}`.
  public var description: String {
    if let from { "\(name) \(from) to \(path)" } else { "\(name) \(path)" }
  }
}

// MARK: JSON

extension FlowPatch: Codable {
  /// A JSON Patch document is a list of operations.
  public init(from decoder: any Decoder) throws {
    self.init(try decoder.singleValueContainer().decode([Operation].self))
  }

  public func encode(to encoder: any Encoder) throws {
    var container = encoder.singleValueContainer()
    try container.encode(operations)
  }
}

extension FlowPatch.Operation: Codable {
  enum CodingKeys: String, CodingKey {
    case op, path, from, value
  }

  /// RFC 6902 ignores members an operation doesn't use; a missing one it needs is an error.
  public init(from decoder: any Decoder) throws {
    let fields = try decoder.container(keyedBy: CodingKeys.self)
    let op = try fields.decode(String.self, forKey: .op)
    let path = try fields.decode(FlowPatch.Pointer.self, forKey: .path)
    // `contains`, not `decodeIfPresent`: `"value": null` is a value.
    func value() throws -> YAMLValue {
      guard fields.contains(.value) else {
        throw DecodingError.keyNotFound(
          CodingKeys.value,
          .init(codingPath: fields.codingPath, debugDescription: "`\(op)` needs a `value`"))
      }
      return try fields.decode(YAMLValue.self, forKey: .value)
    }
    func from() throws -> FlowPatch.Pointer {
      try fields.decode(FlowPatch.Pointer.self, forKey: .from)
    }
    self =
      switch op {
      case "add": .add(path, try value())
      case "remove": .remove(path)
      case "replace": .replace(path, try value())
      case "move": .move(from: try from(), to: path)
      case "copy": .copy(from: try from(), to: path)
      case "test": .test(path, try value())
      default:
        throw DecodingError.dataCorruptedError(
          forKey: .op, in: fields,
          debugDescription: """
            `\(op)` isn't a JSON Patch operation: use add, remove, replace, move, copy or test
            """)
      }
  }

  public func encode(to encoder: any Encoder) throws {
    var fields = encoder.container(keyedBy: CodingKeys.self)
    try fields.encode(name, forKey: .op)
    try fields.encodeIfPresent(from, forKey: .from)
    try fields.encode(path, forKey: .path)
    switch self {
    case .add(_, let value), .replace(_, let value), .test(_, let value):
      try fields.encode(value, forKey: .value)
    case .remove, .move, .copy:
      break
    }
  }
}
