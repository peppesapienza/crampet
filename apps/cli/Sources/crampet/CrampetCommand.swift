import ArgumentParser
import CrampetPrimitives
import Foundation
import os

@main
struct CrampetCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "crampet",
    abstract:
      "Describe a user journey in plain English; get a deterministic, self-healing e2e test.",
    version: Crampet.version,
    subcommands: [
      DoctorCommand.self, InitCommand.self, InspectCommand.self, BuildCommand.self, RunCommand.self,
      EnvCommand.self, AuthCommand.self, DeviceCommand.self, AuthorCommand.self,
    ]
  )

  /// Parses and runs the command, so that every command exits the same way
  /// (docs/08-interfaces.md §4): ArgumentParser's own outcomes (help, usage errors, an `ExitCode`
  /// a command throws) as it decides, and any other error with its message (and a
  /// `CrampetError`'s hint) on stderr and exit code 2, an environment or config error. Exit code
  /// 1 means failed tests, 130 a Ctrl-C.
  static func main() async {
    do {
      let parsed = try parseAsRoot()
      try await cancellingOnInterrupt {
        var command = parsed
        if var asyncCommand = command as? any AsyncParsableCommand {
          try await asyncCommand.run()
        } else {
          try command.run()
        }
      }
    } catch is CancellationError {
      exit(withError: ExitCode(130))
    } catch let error as ExitCode {
      exit(withError: error)
    } catch  where exitCode(running: error) != ExitCode(2) {
      // Help, a version or a usage error; ArgumentParser runs help as a command that throws.
      exit(withError: error)
    } catch {
      StandardError.report(error)
      exit(withError: ExitCode(2))
    }
  }
}

extension CrampetCommand {
  /// Runs `body` as a task the first Ctrl-C cancels, so the command stops its children in order
  /// (each in a process group of its own, which the terminal's SIGINT doesn't reach); a second
  /// Ctrl-C quits at once. An error once cancelled is the cancel's: it throws `CancellationError`.
  static func cancellingOnInterrupt(_ body: sending @escaping () async throws -> Void)
    async throws
  {
    // Ignored first, so a Ctrl-C before the source is ready is lost rather than fatal.
    signal(SIGINT, SIG_IGN)
    // A task of its own, so the signal handler, which can't await, has something to cancel.
    let task = Task(operation: body)
    let source = DispatchSource.makeSignalSource(signal: SIGINT, queue: .main)
    let presses = OSAllocatedUnfairLock(initialState: 0)
    source.setEventHandler {
      let press = presses.withLock {
        $0 += 1
        return $0
      }
      guard press == 1 else { Foundation.exit(130) }
      var output = StandardError()
      print("\nStopping… (Ctrl-C again to quit now)", to: &output)
      task.cancel()
    }
    source.resume()
    defer { source.cancel() }
    do {
      try await task.value
    } catch let error as ExitCode {
      throw error
    } catch  where task.isCancelled {
      throw CancellationError()
    }
  }

  /// The code `main` exits with when parsing or running throws `error`: an `ExitCode`'s own,
  /// ArgumentParser's for help and usage errors, and 2 for any other error.
  static func exitCode(running error: any Error) -> ExitCode {
    if let code = error as? ExitCode { return code }
    let code = exitCode(for: error)
    return code == .failure ? ExitCode(2) : code
  }
}

/// The process's stderr, for `print(_:to:)`.
struct StandardError: TextOutputStream {
  mutating func write(_ string: String) {
    FileHandle.standardError.write(Data(string.utf8))
  }

  /// `error: …`, then a `CrampetError`'s `hint: …`, as every command reports one.
  static func report(_ error: any Error) {
    var output = StandardError()
    let crampet = error as? CrampetError
    print("error: \(crampet?.message ?? error.localizedDescription)", to: &output)
    if let hint = crampet?.hint { print("hint: \(hint)", to: &output) }
  }
}

extension Duration {
  /// `0.4 s`, `1 min 23.4 s`: the same on every Mac, whatever its locale.
  var shown: String {
    // A wall clock that steps back mustn't print `-0.-3 s`.
    let tenths = max(0, Int((self / .milliseconds(100)).rounded()))
    let (minutes, rest) = tenths.quotientAndRemainder(dividingBy: 600)
    let seconds = "\(rest / 10).\(rest % 10) s"
    return minutes > 0 ? "\(minutes) min \(seconds)" : seconds
  }
}
