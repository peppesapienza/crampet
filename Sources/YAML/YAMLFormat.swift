import CrampetPrimitives
import Yams

/// One of Crampet's YAML files (the flow file, `crampet.yaml`): how its reader names the file and
/// its errors. Reading is strict (D17): each type reads its own part through its `Decodable`
/// conformance, refusing unknown keys and wrong kinds with `strictContainer` and friends; this
/// composes the file, decodes it and locates any error in it.
public struct YAMLFormat: Sendable {
  /// A list whose items errors name by one of their keys: a flow's `steps` by `id`, so an error
  /// inside one reads `step s3: …`.
  public struct NamedItems: Sendable {
    let list: String
    let key: String
    let noun: String

    public init(list: some CodingKey, key: some CodingKey, noun: String) {
      self.list = list.stringValue
      self.key = key.stringValue
      self.noun = noun
    }
  }

  /// The file's name in messages when there's no path: `flow`, `crampet.yaml`.
  let name: String
  /// The code of every error reading the file throws.
  let errorCode: CrampetError.Code
  let namedItems: NamedItems?

  public init(name: String, errorCode: CrampetError.Code, namedItems: NamedItems? = nil) {
    self.name = name
    self.errorCode = errorCode
    self.namedItems = namedItems
  }

  /// Reads a file of this format strictly: unknown keys, wrong kinds and broken invariants throw a
  /// `CrampetError` with `errorCode`, located by file, line and column. `source` is the file's path,
  /// for messages.
  public func decode<Value: Decodable>(
    _ type: Value.Type, from yaml: String, source: String? = nil
  ) throws -> Value {
    try read(type, from: yaml, source: source).value
  }

  /// `decode(_:from:source:)`, also returning the file, to locate problems found after reading.
  public func read<Value: Decodable>(
    _ type: Value.Type, from yaml: String, source: String? = nil
  ) throws -> (value: Value, document: YAMLDocument) {
    let root = try compose(yaml, source: source)
    let value = try decode(type, from: root, source: source, byPointer: false)
    return (value, YAMLDocument(root: root, format: self, source: source))
  }

  /// A file of this format as plain data, to edit by path (a patch) and then read with
  /// `decode(_:from:source:)`. Its errors are located like reading errors.
  public func value(of yaml: String, source: String? = nil) throws -> YAMLValue {
    let root = try compose(yaml, source: source)
    do {
      return try YAMLValue(root)
    } catch let error as ReadError {
      throw error.crampetError(in: root, format: self, source: source)
    }
  }

  /// Reads `value` as strictly as a file. It has no lines, so errors are located by JSON Pointer,
  /// a named item by its key: `patched flow at /steps/{id=s4}/tapOn: …`.
  public func decode<Value: Decodable>(
    _ type: Value.Type, from value: YAMLValue, source: String? = nil
  ) throws -> Value {
    try decode(type, from: value.node, source: source, byPointer: true)
  }

  private func compose(_ yaml: String, source: String?) throws -> Node {
    do {
      guard let node = try Yams.compose(yaml: yaml) else {
        throw ReadError(at: [], "The \(name) file is empty")
          .crampetError(in: nil, format: self, source: source)
      }
      return node
    } catch let error as YamlError {
      throw ReadError(error).crampetError(in: nil, format: self, source: source)
    }
  }

  private func decode<Value: Decodable>(
    _ type: Value.Type, from root: Node, source: String?, byPointer: Bool
  ) throws -> Value {
    do {
      return try YAMLDecoder().decode(type, from: root)
    } catch let error as ReadError {
      throw error.crampetError(in: root, format: self, source: source, byPointer: byPointer)
    } catch let error as DecodingError {
      throw ReadError(error)
        .crampetError(in: root, format: self, source: source, byPointer: byPointer)
    }
  }
}

/// A file a `YAMLFormat` read, kept to locate problems found after reading it (a flow calling one
/// that doesn't exist).
public struct YAMLDocument {
  let root: Node
  let format: YAMLFormat
  let source: String?

  /// An error at `path` in the file, located and coded as a reading error is.
  public func error(at path: [any CodingKey], _ message: String, hint: String? = nil)
    -> CrampetError
  {
    ReadError(at: path, message, hint: hint).crampetError(in: root, format: format, source: source)
  }
}
