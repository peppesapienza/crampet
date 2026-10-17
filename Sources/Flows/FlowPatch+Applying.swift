import CrampetPrimitives
import CrampetYAML

extension FlowPatch {
  /// `flow` with the operations applied in order, all or none (RFC 6902), then read as strictly as
  /// a flow file, so a patch can't make a flow that wouldn't read.
  ///
  /// - Throws: `FLOW_INVALID` naming the operation that doesn't apply (`Patch operation 2 (remove
  ///   /steps/{id=s9}): No step has the id s9`), or locating by pointer what makes the result an
  ///   invalid flow (`patched flow at /steps/{id=s4}/tapOn/selector: …`).
  public func applied(to flow: Flow) throws -> Flow {
    var document = try FlowFormat.file.value(of: flow.yaml)
    for (offset, operation) in operations.enumerated() {
      do {
        try document.apply(operation)
      } catch let error as PatchError {
        throw CrampetError.flowInvalid(
          "Patch operation \(offset + 1) (\(operation)): \(error.message)", hint: error.hint)
      }
    }
    return try FlowFormat.file.decode(Flow.self, from: document, source: "patched flow")
  }
}

/// Why an operation doesn't apply, before `applied(to:)` names the operation.
private struct PatchError: Error {
  let message: String
  let hint: String?

  init(_ message: String, hint: String? = nil) {
    self.message = message
    self.hint = hint
  }
}

private typealias Pointer = FlowPatch.Pointer

extension YAMLValue {
  fileprivate mutating func apply(_ operation: FlowPatch.Operation) throws {
    switch operation {
    case .add(let path, let value):
      try add(value, at: path)
    case .remove(let path):
      _ = try remove(path)
    case .replace(let path, let value):
      guard !path.tokens.isEmpty else {
        self = value
        return
      }
      try edit(path) { parent, token, walked in try parent.replace(token, with: value, walked) }
    case .move(let from, let path):
      guard from != path else {
        _ = try value(at: from)
        return
      }
      guard !path.tokens.starts(with: from.tokens) else {
        throw PatchError("`\(path)` is inside `\(from)`, so it can't be moved there")
      }
      try add(try remove(from), at: path)
    case .copy(let from, let path):
      try add(try value(at: from), at: path)
    case .test(let path, let expected):
      let actual = try value(at: path)
      guard actual.isEqual(to: expected) else {
        throw PatchError("`\(path)` is \(actual), not \(expected)")
      }
    }
  }

  /// RFC 6902 `add`: an empty `path` replaces the whole flow.
  private mutating func add(_ value: YAMLValue, at path: Pointer) throws {
    guard !path.tokens.isEmpty else {
      self = value
      return
    }
    try edit(path) { parent, token, walked in try parent.add(value, at: token, walked) }
  }

  private mutating func remove(_ path: Pointer) throws -> YAMLValue {
    try edit(path) { parent, token, walked in try parent.remove(token, walked) }
  }

  // MARK: Walking a pointer

  private func value(at path: Pointer) throws -> YAMLValue {
    var value = self
    var walked: [String] = []
    for token in path.tokens {
      value = try value.child(token, walked)
      walked.append(token)
    }
    return value
  }

  /// Runs `body` on the list or mapping that holds the value `path` names, with that value's token
  /// and the tokens on the way to it.
  @discardableResult
  private mutating func edit<T>(
    _ path: Pointer, _ body: (inout YAMLValue, String, [String]) throws -> T
  ) throws -> T {
    guard let last = path.tokens.last else { throw PatchError("The whole flow can't be removed") }
    return try edit(path.tokens.dropLast()[...], walked: [], last: last, body)
  }

  private mutating func edit<T>(
    _ tokens: ArraySlice<String>, walked: [String], last: String,
    _ body: (inout YAMLValue, String, [String]) throws -> T
  ) throws -> T {
    guard let token = tokens.first else { return try body(&self, last, walked) }
    let next = walked + [token]
    switch self {
    case .mapping(var mapping):
      guard var child = mapping[token] else {
        throw PatchError("`\(Pointer(tokens: next))` doesn't exist")
      }
      let result = try child.edit(tokens.dropFirst(), walked: next, last: last, body)
      mapping[token] = child
      self = .mapping(mapping)
      return result
    case .list(var items):
      let index = try Self.index(of: token, in: items, walked, inserting: false)
      let result = try items[index].edit(tokens.dropFirst(), walked: next, last: last, body)
      self = .list(items)
      return result
    default:
      throw PatchError("`\(Pointer(tokens: walked))` has no `\(token)`: it's \(self)")
    }
  }

  // MARK: Editing a list or mapping

  /// The value `token` names in this list or mapping, which is at `walked`.
  private func child(_ token: String, _ walked: [String]) throws -> YAMLValue {
    switch self {
    case .mapping(let mapping):
      guard let child = mapping[token] else {
        throw PatchError("`\(Pointer(tokens: walked + [token]))` doesn't exist")
      }
      return child
    case .list(let items):
      return items[try Self.index(of: token, in: items, walked, inserting: false)]
    default:
      throw PatchError("`\(Pointer(tokens: walked))` has no `\(token)`: it's \(self)")
    }
  }

  private mutating func add(_ value: YAMLValue, at token: String, _ walked: [String]) throws {
    switch self {
    case .mapping(var mapping):
      mapping[token] = value
      self = .mapping(mapping)
    case .list(var items):
      items.insert(value, at: try Self.index(of: token, in: items, walked, inserting: true))
      self = .list(items)
    default:
      throw PatchError("`\(Pointer(tokens: walked))` has no `\(token)`: it's \(self)")
    }
  }

  private mutating func replace(_ token: String, with value: YAMLValue, _ walked: [String]) throws {
    _ = try child(token, walked)
    switch self {
    case .mapping(var mapping):
      mapping[token] = value
      self = .mapping(mapping)
    case .list(var items):
      items[try Self.index(of: token, in: items, walked, inserting: false)] = value
      self = .list(items)
    default:
      break
    }
  }

  private mutating func remove(_ token: String, _ walked: [String]) throws -> YAMLValue {
    let removed = try child(token, walked)
    switch self {
    case .mapping(var mapping):
      mapping[token] = nil
      self = .mapping(mapping)
    case .list(var items):
      items.remove(at: try Self.index(of: token, in: items, walked, inserting: false))
      self = .list(items)
    default:
      break
    }
    return removed
  }

  /// The index `token` names in `items`, the list at `walked`: `{id=…}` names the step with that
  /// id, `-` the end (only to put a value there), a number a position, except in `steps`.
  private static func index(
    of token: String, in items: [YAMLValue], _ walked: [String], inserting: Bool
  ) throws -> Int {
    let list = Pointer(tokens: walked)
    if let id = Pointer.stepID(token) {
      guard let index = items.firstIndex(where: { $0.stepID == id }) else {
        throw PatchError("No step has the id \(id)")
      }
      return index
    }
    if token == "-" {
      guard inserting else {
        throw PatchError("`\(list)/-` is past the end: only `add`, `move` and `copy` go there")
      }
      return items.count
    }
    guard walked != [Flow.CodingKeys.steps.stringValue] else {
      throw PatchError(
        "Steps are addressed by id, not by position: `/steps/{id=…}`",
        hint: "To add a step at the end, use `/steps/-`")
    }
    // RFC 6901: digits only, no leading zeros.
    guard let index = Int(token), String(index) == token, index >= 0,
      index < items.count || (inserting && index == items.count)
    else {
      throw PatchError("`\(list)` has no item `\(token)`")
    }
    return index
  }

  /// The `id` of a step, when this is one.
  private var stepID: Step.ID? {
    guard case .mapping(let mapping) = self else { return nil }
    return switch mapping[Step.CodingKeys.id.stringValue] {
    case .string(let id)?: Step.ID(rawValue: id)
    case .int(let id)?: Step.ID(rawValue: String(id))
    default: nil
    }
  }

  /// RFC 6902 equality: numbers compare by value, so `1` is `1.0`.
  private func isEqual(to other: YAMLValue) -> Bool {
    switch (self, other) {
    case (.int(let int), .double(let double)), (.double(let double), .int(let int)):
      Double(int) == double
    case (.list(let left), .list(let right)):
      left.count == right.count && zip(left, right).allSatisfy { $0.isEqual(to: $1) }
    case (.mapping(let left), .mapping(let right)):
      left.count == right.count
        && left.allSatisfy { key, value in right[key].map(value.isEqual) ?? false }
    default:
      self == other
    }
  }
}
