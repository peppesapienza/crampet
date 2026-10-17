import CrampetPrimitives

extension FlowPatch {
  /// A JSON Pointer (RFC 6901) into the flow file's data, where a step is named by its id, never by
  /// its position: `/steps/{id=s4}/tapOn/selector`. Other lists take an index, or `-` for the end:
  /// `/steps/{id=s1}/tapOn/fallbacks/0`.
  public struct Pointer: Hashable, Sendable {
    /// Unescaped: `["steps", "{id=s4}", "tapOn", "selector"]`; empty for the whole flow.
    public let tokens: [String]

    public init(tokens: [String]) { self.tokens = tokens }

    /// - Throws: `FLOW_INVALID` when `text` isn't a JSON Pointer.
    public init(_ text: String) throws {
      guard !text.isEmpty else {
        self.init(tokens: [])
        return
      }
      guard text.first == "/" else {
        throw CrampetError.flowInvalid("`\(text)` isn't a JSON Pointer: it starts with `/`")
      }
      let tokens = try text.dropFirst().split(separator: "/", omittingEmptySubsequences: false)
        .map { token in
          guard let unescaped = Self.unescape(token) else {
            throw CrampetError.flowInvalid(
              "`\(text)` isn't a JSON Pointer: `~` is escaped as `~0`, `/` as `~1`")
          }
          return unescaped
        }
      self.init(tokens: tokens)
    }

    /// `/steps/{id=…}` followed by `tokens`.
    public static func step(_ id: Step.ID, _ tokens: String...) -> Pointer {
      Pointer(tokens: [Flow.CodingKeys.steps.stringValue, "{id=\(id)}"] + tokens)
    }

    /// The step it's in or names: `s4` for `/steps/{id=s4}/tapOn`.
    public var step: Step.ID? {
      guard tokens.count >= 2, tokens[0] == Flow.CodingKeys.steps.stringValue else { return nil }
      return Self.stepID(tokens[1])
    }

    /// Its tokens inside `step`: `["tapOn"]` for `/steps/{id=s4}/tapOn`, empty when it names the
    /// step itself.
    public var tokensInStep: ArraySlice<String>? { step == nil ? nil : tokens.dropFirst(2) }

    /// `~0` is `~` and `~1` is `/`; any other `~` makes it invalid.
    private static func unescape(_ token: Substring) -> String? {
      var result = ""
      var iterator = token.makeIterator()
      while let character = iterator.next() {
        guard character == "~" else {
          result.append(character)
          continue
        }
        switch iterator.next() {
        case "0": result.append("~")
        case "1": result.append("/")
        default: return nil
        }
      }
      return result
    }

    /// `s4` for the token `{id=s4}`.
    static func stepID(_ token: String) -> Step.ID? {
      guard token.hasPrefix("{id="), token.hasSuffix("}") else { return nil }
      return Step.ID(rawValue: String(token.dropFirst(4).dropLast()))
    }
  }
}

extension FlowPatch.Pointer: CustomStringConvertible {
  public var description: String {
    tokens.map { "/" + $0.replacing("~", with: "~0").replacing("/", with: "~1") }.joined()
  }
}

extension FlowPatch.Pointer: Codable {
  public init(from decoder: any Decoder) throws {
    let container = try decoder.singleValueContainer()
    do {
      try self.init(container.decode(String.self))
    } catch let error as CrampetError {
      throw DecodingError.dataCorruptedError(in: container, debugDescription: error.message)
    }
  }

  public func encode(to encoder: any Encoder) throws {
    var container = encoder.singleValueContainer()
    try container.encode(description)
  }
}
