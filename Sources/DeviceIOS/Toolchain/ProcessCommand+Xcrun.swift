import CrampetProcesses
import Foundation

extension ProcessCommand {
  /// `xcrun <arguments>`, so tools follow `xcode-select` / `DEVELOPER_DIR`.
  public static func xcrun(_ arguments: [String], environment: [String: String] = [:])
    -> ProcessCommand
  {
    ProcessCommand(URL(filePath: "/usr/bin/xcrun"), arguments, environment: environment)
  }
}

extension Data {
  /// The last `maxLength` bytes as trimmed UTF-8 text, for error messages.
  func tailText(maxLength: Int = 2000) -> String {
    String(decoding: suffix(maxLength), as: UTF8.self)
      .trimmingCharacters(in: .whitespacesAndNewlines)
  }
}
