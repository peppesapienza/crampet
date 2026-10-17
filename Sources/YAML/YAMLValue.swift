import CrampetPrimitives
import Yams

/// A YAML file's data as plain values: what a JSON Patch edits (a flow patch, docs/04-flow-format.md
/// "Versioning & patches") between `YAMLFormat.value(of:)` and reading it strictly with
/// `YAMLFormat.decode(_:from:source:)`. Codable as the JSON value it maps to, so patches carry it.
public enum YAMLValue: Hashable, Sendable {
  case null
  case bool(Bool)
  case int(Int)
  case double(Double)
  case string(String)
  case list([YAMLValue])
  case mapping([String: YAMLValue])
}

extension YAMLValue: Codable {
  public init(from decoder: any Decoder) throws {
    let container = try decoder.singleValueContainer()
    self =
      if container.decodeNil() {
        .null
      } else if let bool = try? container.decode(Bool.self) {
        .bool(bool)
      } else if let int = try? container.decode(Int.self) {
        .int(int)
      } else if let double = try? container.decode(Double.self) {
        .double(double)
      } else if let string = try? container.decode(String.self) {
        .string(string)
      } else if let list = try? container.decode([YAMLValue].self) {
        .list(list)
      } else {
        .mapping(try container.decode([String: YAMLValue].self))
      }
  }

  public func encode(to encoder: any Encoder) throws {
    var container = encoder.singleValueContainer()
    switch self {
    case .null: try container.encodeNil()
    case .bool(let bool): try container.encode(bool)
    case .int(let int): try container.encode(int)
    case .double(let double): try container.encode(double)
    case .string(let string): try container.encode(string)
    case .list(let list): try container.encode(list)
    case .mapping(let mapping): try container.encode(mapping)
    }
  }
}

extension YAMLValue {
  /// A scalar's kind is its resolved tag, so a quoted `"500"` stays text, as the strict reader sees it.
  init(_ node: Node, at path: [any CodingKey] = []) throws {
    switch node {
    case .scalar(let scalar):
      let tag = node.tag
      self =
        if tag == Tag(.null) {
          .null
        } else if tag == Tag(.bool), let bool = Bool.construct(from: scalar) {
          .bool(bool)
        } else if tag == Tag(.int), let int = Int.construct(from: scalar) {
          .int(int)
        } else if tag == Tag(.float), let double = Double.construct(from: scalar) {
          .double(double)
        } else {
          .string(scalar.string)
        }
    case .sequence(let items):
      self = .list(try items.enumerated().map { try YAMLValue($1, at: path + [IndexKey($0)]) })
    case .mapping(let pairs):
      var mapping: [String: YAMLValue] = [:]
      for (key, value) in pairs {
        guard let name = key.string else {
          throw ReadError(at: path, "Only text keys are supported")
        }
        mapping[name] = try YAMLValue(value, at: path + [AnyKey(name)])
      }
      self = .mapping(mapping)
    case .alias:
      throw ReadError(at: path, "Aliases aren't supported")
    }
  }

  /// A node the strict reader reads as this value: text double-quoted, everything else plain.
  var node: Node {
    switch self {
    case .null: Node("null", Tag(.null), .plain)
    case .bool(let bool): Node(bool ? "true" : "false", Tag(.bool), .plain)
    case .int(let int): Node(String(int), Tag(.int), .plain)
    case .double(let double): Node(String(double), Tag(.float), .plain)
    case .string(let string): Node(string, Tag(.str), .doubleQuoted)
    case .list(let items): Node(items.map(\.node))
    case .mapping(let mapping):
      Node(mapping.sorted { $0.key < $1.key }.map { (Node($0.key, Tag(.str)), $0.value.node) })
    }
  }
}

/// An index into a list, in a coding path.
struct IndexKey: CodingKey {
  let index: Int
  var intValue: Int? { index }
  var stringValue: String { "\(index)" }

  init(_ index: Int) { self.index = index }
  init?(stringValue: String) { nil }
  init(intValue: Int) { self.init(intValue) }
}

extension YAMLValue: CustomStringConvertible {
  /// As JSON, for messages: `{"label": "Continue"}`.
  public var description: String {
    switch self {
    case .null: "null"
    case .bool(let bool): "\(bool)"
    case .int(let int): "\(int)"
    case .double(let double): "\(double)"
    case .string(let string): Self.quoted(string)
    case .list(let items): "[" + items.map(\.description).joined(separator: ", ") + "]"
    case .mapping(let mapping):
      "{"
        + mapping.sorted { $0.key < $1.key }.map { "\(Self.quoted($0.key)): \($0.value)" }
        .joined(separator: ", ") + "}"
    }
  }

  private static func quoted(_ text: String) -> String {
    "\""
      + text.replacing("\\", with: "\\\\").replacing("\"", with: "\\\"")
      .replacing("\n", with: "\\n") + "\""
  }
}
