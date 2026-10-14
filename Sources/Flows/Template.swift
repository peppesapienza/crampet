import CrampetPrimitives

/// A string in a flow that may contain variables: `test+${run.id}@example.com`,
/// `${secrets.TEST_USER_PASSWORD}` (docs/04-flow-format.md, Variables). Parsed when the flow is
/// read, so a typo in a variable fails there; resolved by the runner.
///
/// `$$` is a literal `$`. A `$` not followed by `{` or `$` is literal too, so `$4.99` needs no
/// escaping.
public struct Template: Hashable, Sendable, CustomStringConvertible {
  public enum Part: Hashable, Sendable {
    case literal(String)
    case variable(Variable)
  }

  public enum Variable: Hashable, Sendable {
    /// `${vars.NAME}`: from `--var`, the env var `NAME` or the environment's
    /// `.crampet/env/<name>.env` (D40).
    case value(String)
    /// `${secrets.NAME}`: from `SECRET_NAME` or the environment's `.crampet/env/<name>.env` (D39,
    /// D40); never logged.
    case secret(String)
    /// `${run.id}`
    case runID
    /// `${run.timestamp}`
    case runTimestamp
    /// `${platform}`
    case platform
  }

  /// Adjacent literals are merged; there are no empty ones.
  public let parts: [Part]

  /// - Throws: `FLOW_INVALID` for an unterminated `${`, an unknown namespace or a bad name.
  public init(_ string: String) throws {
    var parts: [Part] = []
    var literal = ""
    var rest = Substring(string)
    while let dollar = rest.firstIndex(of: "$") {
      literal += rest[..<dollar]
      let after = rest[rest.index(after: dollar)...]
      if after.first == "$" {
        literal += "$"
        rest = after.dropFirst()
      } else if after.first == "{" {
        guard let close = after.firstIndex(of: "}") else {
          throw CrampetError.flowInvalid("`${` without a closing `}` in \"\(string)\"")
        }
        if !literal.isEmpty { parts.append(.literal(literal)) }
        literal = ""
        parts.append(
          .variable(try Variable(String(after[after.index(after: after.startIndex)..<close]))))
        rest = after[after.index(after: close)...]
      } else {
        literal += "$"
        rest = after
      }
    }
    literal += rest
    if !literal.isEmpty { parts.append(.literal(literal)) }
    self.parts = parts
  }

  public init(literal: String) {
    parts = literal.isEmpty ? [] : [.literal(literal)]
  }

  /// Whether any part is a secret, which may only go where Crampet never logs or matches it.
  public var containsSecret: Bool {
    parts.contains {
      if case .variable(.secret) = $0 { true } else { false }
    }
  }

  /// The template as written in a flow file, escaping a `$` only where it would otherwise start a
  /// variable or an escape.
  public var description: String {
    var text = ""
    for (index, part) in parts.enumerated() {
      switch part {
      case .literal(let literal):
        let nextIsVariable = index + 1 < parts.count
        for (offset, character) in zip(literal.indices, literal) {
          text.append(character)
          guard character == "$" else { continue }
          let next = literal.index(after: offset)
          let following = next < literal.endIndex ? literal[next] : (nextIsVariable ? "$" : nil)
          if following == "{" || following == "$" { text.append("$") }
        }
      case .variable(let variable):
        text += "${\(variable)}"
      }
    }
    return text
  }

  /// The string with every variable replaced by `value(variable)`.
  public func resolved(_ value: (Variable) throws -> String) rethrows -> String {
    try parts.map { part in
      switch part {
      case .literal(let text): text
      case .variable(let variable): try value(variable)
      }
    }.joined()
  }
}

extension Template.Variable: CustomStringConvertible {
  /// - Throws: `FLOW_INVALID` unless `expression` is one of the forms in
  ///   docs/04-flow-format.md (Variables).
  init(_ expression: String) throws {
    switch expression {
    case "run.id": self = .runID
    case "run.timestamp": self = .runTimestamp
    case "platform": self = .platform
    default:
      let parts = expression.split(separator: ".", maxSplits: 1, omittingEmptySubsequences: false)
      let name = parts.count == 2 && parts[1].isVariableName ? String(parts[1]) : nil
      switch (parts.first, name) {
      case ("vars", let name?): self = .value(name)
      case ("secrets", let name?): self = .secret(name)
      default:
        throw CrampetError.flowInvalid(
          "`${\(expression)}` isn't a variable",
          hint: "Use ${vars.NAME}, ${secrets.NAME}, ${run.id}, ${run.timestamp} or ${platform}")
      }
    }
  }

  /// The expression inside `${…}`.
  public var description: String {
    switch self {
    case .value(let name): "vars.\(name)"
    case .secret(let name): "secrets.\(name)"
    case .runID: "run.id"
    case .runTimestamp: "run.timestamp"
    case .platform: "platform"
    }
  }
}

extension Substring {
  /// `[A-Za-z_][A-Za-z0-9_]*`
  fileprivate var isVariableName: Bool {
    guard let first, first.isASCII, first.isLetter || first == "_" else { return false }
    return allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_") }
  }
}
