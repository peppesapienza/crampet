import CrampetPrimitives

// How a flow file spells a selector: one flow-style mapping, e.g.
// `{ role: cell, index: 2, childOf: { id: "pay.list" } }`.

extension ElementSelector: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case id, role, label, text, value, index, point
  }

  /// The keys of `point`, which Primitives' `Point` decodes.
  private static let pointKeys = ["x", "y"]

  private static func point(in fields: KeyedDecodingContainer<CodingKeys>) throws -> Point {
    let decoder = try fields.superDecoder(forKey: .point)
    try decoder.refuseKeys(except: pointKeys, in: "point")
    return try Point(from: decoder)
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(
      keyedBy: CodingKeys.self, "a selector", also: Relation.Kind.stringValues)
    let relationFields = try decoder.container(keyedBy: Relation.Kind.self)
    let relations = try Relation.Kind.allCases.compactMap { kind in
      try relationFields.decodeIfPresent(ElementSelector.self, forKey: kind).map {
        Relation(kind, $0)
      }
    }
    let point = try fields.contains(.point) ? Self.point(in: fields) : nil
    let identifier = try fields.decodeIfPresent(TextMatch.self, forKey: .id)
    let role = try fields.decodeKeywordIfPresent(Role.self, forKey: .role, "role")
    let label = try fields.decodeIfPresent(TextMatch.self, forKey: .label)
    let text = try fields.decodeIfPresent(TextMatch.self, forKey: .text)
    let value = try fields.decodeIfPresent(TextMatch.self, forKey: .value)
    let index = try fields.decodeIfPresent(Int.self, forKey: .index)
    self = try decoder.checking {
      try ElementSelector(
        identifier: identifier, role: role, label: label, text: text, value: value, index: index,
        relations: relations, point: point)
    }
  }
}

extension ElementSelector.TextMatch: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case equals, contains, matches
  }

  /// `"Sign in"`, `{ contains: "card" }` or `{ matches: "^Card \\d+$" }`.
  public init(from decoder: any Decoder) throws {
    guard (try? decoder.container(keyedBy: CodingKeys.self)) != nil else {
      self = .equals(try Template(from: decoder))
      return
    }
    let keys: [CodingKeys] = [.contains, .matches]
    try decoder.refuseKeys(except: keys.map(\.stringValue), in: "a text match")
    self = try Self(oneOf: keys, in: decoder, "a text match")
  }

  /// The one of `keys` that the mapping has (`assertText` also allows `equals`).
  init(oneOf keys: [CodingKeys], in decoder: any Decoder, _ what: String) throws {
    let fields = try decoder.container(keyedBy: CodingKeys.self)
    let present = keys.filter(fields.contains)
    guard present.count == 1, let key = present.first else {
      throw ReadError(
        at: decoder.codingPath,
        "\(what) needs exactly one of `\(keys.map(\.stringValue).joined(separator: "`, `"))`")
    }
    switch key {
    case .equals: self = .equals(try fields.decode(Template.self, forKey: key))
    case .contains: self = .contains(try fields.decode(Template.self, forKey: key))
    case .matches:
      let pattern = try fields.decode(String.self, forKey: key)
      self = try fields.checking(key) { try .matching(pattern) }
    }
  }
}
