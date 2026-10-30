import CrampetProcesses
import Foundation

/// The agent variables the user's login shell exports (ADR-0017): what an app opened from the Dock
/// doesn't inherit, like `ANTHROPIC_API_KEY` in `~/.zshrc`. Faked in tests.
public protocol LoginShellReading: Sendable {
  /// - Parameter refresh: Reads the shell again instead of answering from an earlier read.
  /// - Returns: Only the variables `ClaudeCodeCLI.isAgentVariable` accepts; none when the shell
  ///   can't be read.
  func agentVariables(refresh: Bool) async -> [String: String]
}

/// Runs `$SHELL -l -i -c env` once and keeps the answer, since a profile can take a second.
public actor LoginShell: LoginShellReading {
  private let runner: any ProcessRunning
  private let environment: [String: String]
  private var read: Task<[String: String], Never>?

  public init(
    runner: some ProcessRunning = ProcessRunner(),
    environment: [String: String] = ProcessInfo.processInfo.environment
  ) {
    self.runner = runner
    self.environment = environment
  }

  public func agentVariables(refresh: Bool = false) async -> [String: String] {
    if refresh || read == nil {
      // A task of its own so callers asking at once share one shell, and a cancelled caller
      // doesn't leave the answer half-read for the others.
      read = Task { [runner, environment] in await Self.readShell(runner, environment) }
    }
    return await read?.value ?? [:]
  }

  /// A CI job's shell is the job itself: its variables are already the process's.
  private static func readShell(
    _ runner: any ProcessRunning, _ environment: [String: String]
  ) async -> [String: String] {
    guard let shell = environment["SHELL"], !shell.isEmpty, environment["CI"] == nil else {
      return [:]
    }
    // `-i` too: zsh reads ~/.zshrc only for interactive shells. The marker skips whatever the
    // profile prints first.
    let command = ProcessCommand(
      URL(filePath: shell), ["-l", "-i", "-c", "printf '\(marker)'; /usr/bin/env -0"],
      environment: environment.filter {
        ["HOME", "USER", "LOGNAME", "PATH", "TMPDIR"].contains($0.key)
      },
      inheritsEnvironment: false, detachesFromTerminal: true)
    guard let output = try? await runner.run(command, timeout: .seconds(5), check: false) else {
      return [:]
    }
    return Self.agentVariables(in: output.stdoutText)
  }

  static let marker = "__CRAMPET_ENV__"

  /// The agent variables in `env -0`'s output after `marker`.
  static func agentVariables(in output: String) -> [String: String] {
    guard let start = output.range(of: marker, options: .backwards) else { return [:] }
    let pairs = output[start.upperBound...].split(separator: "\0").compactMap {
      entry -> (String, String)? in
      let parts = entry.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
      return parts.count == 2 ? (String(parts[0]), String(parts[1])) : nil
    }
    return Dictionary(pairs.filter { ClaudeCodeCLI.isAgentVariable($0.0) }) { $1 }
  }
}
