import CrampetPrimitives

// Decoding a flow file strictly (D17): unknown keys, booleans other than `true`/`false` and
// unknown keywords are `ReadError`s, located by `Flow(yaml:)`.

/// Any key of a mapping.
struct AnyKey: CodingKey {
  let stringValue: String
  var intValue: Int? { nil }

  init(_ stringValue: String) { self.stringValue = stringValue }
  init(stringValue: String) { self.init(stringValue) }
  init?(intValue: Int) { nil }
}

/// An index into a list.
struct IndexKey: CodingKey {
  let intValue: Int?
  var stringValue: String { "\(intValue ?? 0)" }

  init(_ index: Int) { intValue = index }
  init?(stringValue: String) { nil }
  init(intValue: Int) { self.init(intValue) }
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
