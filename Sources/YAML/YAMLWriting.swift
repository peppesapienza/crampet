/// A canonical writer of one of Crampet's YAML files: it appends lines in a fixed layout, and
/// spells scalars so that the strict reader reads them back unchanged.
public protocol YAMLWriting {
  var lines: [String] { get set }
}

extension YAMLWriting {
  /// The lines, as a file.
  public var text: String { lines.joined(separator: "\n") + "\n" }

  /// `key:` at `level` (two spaces each), followed by `value` when there is one.
  public mutating func line(_ level: Int, _ key: some CodingKey, _ value: String? = nil) {
    let indent = String(repeating: "  ", count: level)
    lines.append(indent + key.stringValue + ":" + (value.map { " " + $0 } ?? ""))
  }

  /// `- key: value` at `level`: the first line of a list item, whose other keys go one level
  /// deeper.
  public mutating func item(_ level: Int, _ key: some CodingKey, _ value: String) {
    let indent = String(repeating: "  ", count: level)
    lines.append(indent + "- " + key.stringValue + ": " + value)
  }

  // MARK: Flow-style collections

  /// `{ key: value, … }`; the values are already spelled.
  public func map(_ pairs: [(any CodingKey, String)]) -> String {
    "{ " + pairs.map { "\($0.0.stringValue): \($0.1)" }.joined(separator: ", ") + " }"
  }

  /// `[item, …]`; the items are already spelled.
  public func list(_ items: [String]) -> String {
    "[" + items.joined(separator: ", ") + "]"
  }

  // MARK: Scalars

  /// `text` unquoted when plain YAML reads it back as the same text, else quoted.
  public func plain(_ text: String) -> String { plain(text, inFlow: false) }

  /// `text` unquoted when plain YAML inside a flow collection reads it back as the same text,
  /// else quoted.
  public func flowPlain(_ text: String) -> String { plain(text, inFlow: true) }

  /// Inside a flow collection (`inFlow`) commas would end the value, so there they need quotes.
  private func plain(_ text: String, inFlow: Bool) -> String {
    let punctuation = inFlow ? " _.'/()@+-?!&" : " _.,'/()@+-?!&"
    guard let first = text.first, first.isLetter || first == "_", text.last != " ",
      text.allSatisfy({ $0.isLetter || $0.isNumber || punctuation.contains($0) }),
      !text.contains("  "), !yamlReservedWords.contains(text.lowercased())
    else { return quoted(text) }
    return text
  }

  /// A YAML double-quoted scalar (JSON-style escapes).
  public func quoted(_ text: String) -> String {
    var result = "\""
    for scalar in text.unicodeScalars {
      switch scalar {
      case "\"": result += "\\\""
      case "\\": result += "\\\\"
      case "\n": result += "\\n"
      case "\t": result += "\\t"
      case "\r": result += "\\r"
      case _ where scalar.value < 0x20 || scalar.value == 0x7F:
        let hex = String(scalar.value, radix: 16, uppercase: true)
        result += "\\u" + String(repeating: "0", count: 4 - hex.count) + hex
      default: result.unicodeScalars.append(scalar)
      }
    }
    return result + "\""
  }
}

/// Words some YAML readers take for booleans or null.
private let yamlReservedWords: Set = ["true", "false", "yes", "no", "on", "off", "y", "n", "null"]
