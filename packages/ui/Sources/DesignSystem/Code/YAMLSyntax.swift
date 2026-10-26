import SwiftUI

/// YAML's tokens for highlighting, found line by line without parsing, so text that doesn't read
/// yet (while it's typed) still colours: keys, quoted strings, plain values and comments.
public enum YAMLSyntax {
  public enum Kind: Sendable, Hashable {
    case key
    case string
    /// A number, boolean or null.
    case value
    case comment
  }

  public struct Token: Sendable, Hashable {
    public let kind: Kind
    public let range: Range<String.Index>
  }

  public static func tokens(in text: String) -> [Token] {
    var tokens: [Token] = []
    var lineStart = text.startIndex
    while lineStart < text.endIndex {
      let lineEnd = text[lineStart...].firstIndex(of: "\n") ?? text.endIndex
      tokens += self.tokens(inLine: text[lineStart..<lineEnd])
      lineStart = lineEnd < text.endIndex ? text.index(after: lineEnd) : lineEnd
    }
    return tokens
  }

  private static func tokens(inLine line: Substring) -> [Token] {
    var tokens: [Token] = []
    var index = line.startIndex
    var wordStart: String.Index?
    /// Inside `[…]` or `{…}`, where plain values stay uncoloured, as the prototype draws them.
    var inFlow = false
    /// Where a block mapping's value starts, after a key's `: `.
    var blockValue: String.Index?
    func endWord(at end: String.Index) {
      guard let start = wordStart else { return }
      wordStart = nil
      let word = line[start..<end]
      if end < line.endIndex, line[end] == ":",
        line.index(after: end) == line.endIndex || line[line.index(after: end)] == " "
      {
        tokens.append(Token(kind: .key, range: start..<end))
        if !inFlow, line.index(after: end) < line.endIndex {
          blockValue = line.index(end, offsetBy: 2)
        }
      } else if word.isPlainValue {
        tokens.append(Token(kind: .value, range: start..<end))
      }
    }
    while index < line.endIndex {
      if let start = blockValue {
        blockValue = nil
        if let value = line.plainScalar(from: start) {
          tokens.append(Token(kind: line[value].isPlainValue ? .value : .string, range: value))
          if let comment = line[value.upperBound...].range(of: "#") {
            tokens.append(Token(kind: .comment, range: comment.lowerBound..<line.endIndex))
          }
          return tokens
        }
      }
      let character = line[index]
      if character == "[" || character == "{" { inFlow = true }
      // A quote opens a string only where a value starts: the one in `user's` doesn't.
      if (character == "\"" || character == "'") && wordStart == nil
        && (index == line.startIndex || " [{,:".contains(line[line.index(before: index)]))
      {
        endWord(at: index)
        let end = line.closingQuote(character, after: index)
        tokens.append(Token(kind: .string, range: index..<end))
        index = end
        continue
      }
      if character == "#", index == line.startIndex || line[line.index(before: index)] == " " {
        endWord(at: index)
        tokens.append(Token(kind: .comment, range: index..<line.endIndex))
        return tokens
      }
      if character.isLetter || character.isNumber || "_-.~".contains(character) {
        if wordStart == nil { wordStart = index }
      } else {
        endWord(at: index)
      }
      index = line.index(after: index)
    }
    endWord(at: line.endIndex)
    return tokens
  }

  /// `text` with each token in its colour; the rest keeps the view's.
  public static func highlighted(_ text: String) -> AttributedString {
    var attributed = AttributedString(text)
    highlight(&attributed)
    return attributed
  }

  /// Colours `attributed`'s tokens in place, leaving its characters, so an editor keeps its
  /// selection.
  public static func highlight(_ attributed: inout AttributedString) {
    let text = String(attributed.characters)
    attributed.foregroundColor = nil
    for token in tokens(in: text) {
      guard let range = Range(token.range, in: attributed) else { continue }
      attributed[range].foregroundColor = token.kind.color
    }
  }
}

extension YAMLSyntax.Kind {
  fileprivate var color: Color {
    switch self {
    case .key: .syntaxKey
    case .string: .syntaxString
    case .value: .syntaxValue
    case .comment: .inkSubtle
    }
  }
}

extension Substring {
  /// The index after the quote that closes the one at `start`, or the line's end; `\` escapes in
  /// double quotes, a doubled `'` in single ones.
  fileprivate func closingQuote(_ quote: Character, after start: Index) -> Index {
    var index = self.index(after: start)
    while index < endIndex {
      let character = self[index]
      let next = self.index(after: index)
      if quote == "\"" && character == "\\" && next < endIndex {
        index = self.index(after: next)
        continue
      }
      if character == quote {
        if quote == "'", next < endIndex, self[next] == "'" {
          index = self.index(after: next)
          continue
        }
        return next
      }
      index = next
    }
    return endIndex
  }

  /// The plain value that fills the rest of the line from `start`, without a trailing comment or
  /// spaces; `nil` when the value is quoted, a flow collection, an anchor, alias or block scalar.
  fileprivate func plainScalar(from start: Index) -> Range<Index>? {
    let rest = self[start...]
    guard let first = rest.first(where: { $0 != " " }), !"\"'[{&*|>#".contains(first) else {
      return nil
    }
    let valueStart = rest.firstIndex(of: first)!
    let end = rest.range(of: " #")?.lowerBound ?? endIndex
    let value = self[valueStart..<end]
    let trimmedEnd = value.lastIndex(where: { $0 != " " }).map { self.index(after: $0) } ?? end
    return valueStart..<trimmedEnd
  }

  fileprivate var isPlainValue: Bool {
    ["true", "false", "null", "~"].contains(self) || Double(self) != nil
  }
}
