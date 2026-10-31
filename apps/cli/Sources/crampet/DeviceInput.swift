import CrampetPrimitives
import Foundation

/// One line typed at the `crampet device` prompt.
enum DeviceInput: Equatable {
  case empty
  case quit
  /// `tools`: every tool and its one-line description.
  case tools
  /// `help [tool]`.
  case help(tool: String?)
  /// `observe`, `tap {"ref":"e3"}`, `scroll direction=down`: a tool and its arguments as a JSON
  /// object (`""` for none).
  case call(tool: String, arguments: String)

  /// - Throws: `INVALID_ARGS` for a line that isn't a command.
  init(line: String) throws {
    let line = line.trimmingCharacters(in: .whitespaces)
    guard !line.isEmpty else {
      self = .empty
      return
    }
    let split = line.firstIndex(where: \.isWhitespace) ?? line.endIndex
    let word = String(line[..<split])
    let rest = line[split...].trimmingCharacters(in: .whitespaces)
    switch word {
    case "quit", "exit", "q":
      self = .quit
    case "tools":
      self = .tools
    case "help":
      self = .help(tool: rest.isEmpty ? nil : rest)
    default:
      guard word.isToolName else {
        throw CrampetError(
          code: .invalidArguments, message: "`\(word)` isn't a tool name",
          hint: "Type `tools` for the list, or `help`")
      }
      self = .call(tool: word, arguments: try Self.arguments(rest, of: word))
    }
  }

  /// `{"ref":"e3"}` as it is, or `ref=e3 timeout_ms=500` as a JSON object: a value that is a JSON
  /// number, boolean or null stays one, anything else is a string.
  private static func arguments(_ text: String, of tool: String) throws -> String {
    guard !text.isEmpty, !text.hasPrefix("{") else { return text }
    var object: [String: Any] = [:]
    for pair in text.split(whereSeparator: \.isWhitespace) {
      guard let equals = pair.firstIndex(of: "="), equals != pair.startIndex else {
        throw CrampetError(
          code: .invalidArguments, message: "`\(pair)` isn't name=value",
          hint: #"Write the arguments of `\#(tool)` as {"ref":"e3"} or ref=e3"#)
      }
      let value = String(pair[pair.index(after: equals)...])
      object[String(pair[..<equals])] = value.jsonScalar ?? value
    }
    let data = try JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
    return String(decoding: data, as: UTF8.self)
  }
}

extension String {
  /// A tool name: snake_case.
  fileprivate var isToolName: Bool {
    first?.isLetter == true && allSatisfy { $0.isLetter || $0.isNumber || $0 == "_" }
  }

  /// The number, boolean or null this text is as JSON, if it is one.
  fileprivate var jsonScalar: Any? {
    guard self == "true" || self == "false" || self == "null" || Double(self) != nil,
      let value = try? JSONSerialization.jsonObject(
        with: Data(utf8), options: [.fragmentsAllowed])
    else { return nil }
    return value
  }
}
