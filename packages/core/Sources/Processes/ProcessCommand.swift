import CrampetPrimitives
import Foundation

/// A subprocess to run: executable, arguments, extra environment and working directory.
public struct ProcessCommand: Hashable, Sendable, CustomStringConvertible {
  public var executable: URL
  public var arguments: [String]
  /// Merged over the current process's environment, or the whole environment when
  /// `inheritsEnvironment` is false.
  public var environment: [String: String]
  /// False for children that mustn't see this process's variables (e.g. `claude`, which would
  /// otherwise pick up a parent Claude Code session's API endpoint and credentials).
  public var inheritsEnvironment: Bool
  public var currentDirectory: URL?
  /// Starts the child in a session of its own, with no controlling terminal: an interactive shell
  /// started from a terminal otherwise stops itself trying to take it (SIGTTIN).
  public var detachesFromTerminal: Bool

  public init(
    _ executable: URL,
    _ arguments: [String] = [],
    environment: [String: String] = [:],
    inheritsEnvironment: Bool = true,
    currentDirectory: URL? = nil,
    detachesFromTerminal: Bool = false
  ) {
    self.executable = executable
    self.arguments = arguments
    self.environment = environment
    self.inheritsEnvironment = inheritsEnvironment
    self.currentDirectory = currentDirectory
    self.detachesFromTerminal = detachesFromTerminal
  }

  /// Shell-like rendering for logs and error messages (not for execution).
  public var description: String {
    ([executable.lastPathComponent] + arguments)
      .map { $0.contains(where: \.isWhitespace) || $0.isEmpty ? "'\($0)'" : $0 }
      .joined(separator: " ")
  }
}

public struct ProcessOutput: Hashable, Sendable {
  public let command: ProcessCommand
  /// The exit status, or 128 + signal number when the process was killed by a signal.
  public let exitCode: Int32
  public let stdout: Data
  public let stderr: Data

  public init(command: ProcessCommand, exitCode: Int32, stdout: Data, stderr: Data) {
    self.command = command
    self.exitCode = exitCode
    self.stdout = stdout
    self.stderr = stderr
  }

  public var succeeded: Bool { exitCode == 0 }
  public var stdoutText: String { String(decoding: stdout, as: UTF8.self) }
  public var stderrText: String { String(decoding: stderr, as: UTF8.self) }

  /// `PROCESS_FAILED` with the command, status and the tail of its output.
  public var failure: CrampetError {
    let detail = (stderr.isEmpty ? stdout : stderr).tailText()
    return CrampetError(
      code: .processFailed,
      message: "`\(command)` exited with status \(exitCode)" + (detail.isEmpty ? "" : ": \(detail)")
    )
  }
}

extension Data {
  /// The last `maxLength` bytes as trimmed UTF-8 text, for error messages.
  func tailText(maxLength: Int = 2000) -> String {
    String(decoding: suffix(maxLength), as: UTF8.self)
      .trimmingCharacters(in: .whitespacesAndNewlines)
  }
}
