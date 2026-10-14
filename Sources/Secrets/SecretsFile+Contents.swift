import CrampetPrimitives
import Foundation

extension SecretsFile {
  /// A dotenv file's lines and the `NAME=value` entries among them.
  ///
  /// - Blank lines and lines starting with `#` are comments; `export ` before a name is allowed.
  /// - A value is bare (up to a ` #` comment, trimmed), in single quotes (literal), or in double
  ///   quotes (with `\n`, `\r`, `\t`, `\"` and `\\` escapes). It ends with its line.
  /// - When a name appears twice, the last one wins.
  ///
  /// Errors name a line by its number, never its text, which may hold a secret.
  struct Contents {
    struct Entry {
      let name: String
      let value: String
      /// Its index in `lines`.
      let line: Int
    }

    private(set) var lines: [String]
    private(set) var entries: [Entry]

    /// - Parameter source: what errors call the file.
    /// - Throws: `CONFIG_INVALID` for a line that's neither a comment nor `NAME=value`.
    init(_ text: String, source: String) throws {
      // `\r\n` is one `Character`, and a newline too.
      var lines = text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        .map(String.init)
      if lines.last == "" { lines.removeLast() }
      self.lines = lines
      entries = try lines.indices.compactMap { index in
        do {
          return try Entry(lines[index], line: index)
        } catch let problem as Problem {
          throw CrampetError(
            code: .configInvalid, message: "\(source):\(index + 1): \(problem.message)",
            hint: "Write one NAME=value per line; quote a value with spaces or #")
        }
      }
    }

    /// The value of every name, the last one where a name appears twice.
    var values: [String: String] {
      Dictionary(entries.map { ($0.name, $0.value) }) { $1 }
    }

    /// The values that are set: an empty one is unset (D39).
    var secrets: [String: String] { values.filter { !$0.value.isEmpty } }

    /// The file's text with `values` set: a name already there keeps its first line (later ones
    /// go), a new one is added at the end; comments and other entries stay as they are.
    func text(setting values: [(name: String, value: String)]) -> String {
      var lines = self.lines
      var removed = Set<Int>()
      var added: [String] = []
      for (name, value) in values {
        let assignment = "\(name)=\(value.dotenvQuoted)"
        let found = entries.filter { $0.name == name }.map(\.line)
        if let first = found.first {
          lines[first] = assignment
          removed.formUnion(found.dropFirst())
        } else {
          added.append(assignment)
        }
      }
      let kept = lines.indices.filter { !removed.contains($0) }.map { lines[$0] }
      return (kept + added).map { $0 + "\n" }.joined()
    }
  }

  /// Why a line isn't an entry. Never holds the line's text.
  fileprivate struct Problem: Error {
    let message: String
  }
}

extension SecretsFile.Contents: CustomStringConvertible, CustomDebugStringConvertible,
  CustomReflectable
{
  /// Names only, so logs and test failures can't leak a value.
  var description: String { "SecretsFile.Contents(names: \(entries.map(\.name)))" }
  var debugDescription: String { description }
  var customMirror: Mirror { Mirror(self, children: ["names": entries.map(\.name)]) }
}

extension SecretsFile.Contents.Entry {
  /// `nil` for a blank line or a comment.
  fileprivate init?(_ text: String, line: Int) throws {
    var rest = Substring(text).drop { $0 == " " || $0 == "\t" }
    if rest.isEmpty || rest.hasPrefix("#") { return nil }
    if rest.hasPrefix("export ") { rest = rest.dropFirst("export ".count) }
    guard let equals = rest.firstIndex(of: "=") else {
      throw SecretsFile.Problem(message: "expected NAME=value")
    }
    let name = rest[..<equals].trimmingCharacters(in: .whitespaces)
    guard name.isSecretName else {
      throw SecretsFile.Problem(
        message: "a name is letters, digits and _, and doesn't start with a digit")
    }
    self.name = String(name)
    value = try rest[rest.index(after: equals)...].dotenvValue
    self.line = line
  }
}

extension Substring {
  /// The value after a dotenv `=`.
  fileprivate var dotenvValue: String {
    get throws {
      let text = drop { $0 == " " || $0 == "\t" }
      guard let quote = text.first, quote == "\"" || quote == "'" else {
        let comment = text.firstRange(of: " #")?.lowerBound ?? text.endIndex
        return text[..<comment].trimmingCharacters(in: .whitespaces)
      }
      var value = ""
      var index = text.index(after: text.startIndex)
      while index < text.endIndex, text[index] != quote {
        if quote == "\"", text[index] == "\\", text.index(after: index) < text.endIndex {
          index = text.index(after: index)
          switch text[index] {
          case "n": value.append("\n")
          case "r": value.append("\r")
          case "t": value.append("\t")
          case "\"", "\\": value.append(text[index])
          default: value.append("\\\(text[index])")
          }
        } else {
          value.append(text[index])
        }
        index = text.index(after: index)
      }
      guard index < text.endIndex else {
        throw SecretsFile.Problem(message: "a quoted value has no closing \(quote)")
      }
      let after = text[text.index(after: index)...].trimmingCharacters(in: .whitespaces)
      guard after.isEmpty || after.hasPrefix("#") else {
        throw SecretsFile.Problem(message: "unexpected text after a quoted value")
      }
      return value
    }
  }

}

extension String {
  /// `[A-Za-z_][A-Za-z0-9_]*`, as in `${secrets.NAME}`.
  var isSecretName: Bool {
    guard let first, first == "_" || (first.isASCII && first.isLetter) else { return false }
    return allSatisfy { $0 == "_" || ($0.isASCII && ($0.isLetter || $0.isNumber)) }
  }

  /// As a dotenv value: bare when it reads back the same, else in double quotes with escapes.
  fileprivate var dotenvQuoted: String {
    let plain = !isEmpty && allSatisfy { !" \t#\"'\\\n\r".contains($0) }
    guard !plain else { return self }
    var quoted = "\""
    for character in self {
      switch character {
      case "\n": quoted += "\\n"
      case "\r": quoted += "\\r"
      case "\t": quoted += "\\t"
      case "\"": quoted += "\\\""
      case "\\": quoted += "\\\\"
      default: quoted.append(character)
      }
    }
    return quoted + "\""
  }
}
