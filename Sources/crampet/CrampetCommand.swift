import ArgumentParser
import CrampetPrimitives
import Foundation

@main
struct CrampetCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "crampet",
    abstract:
      "Describe a user journey in plain English; get a deterministic, self-healing e2e test.",
    version: Crampet.version,
    subcommands: [
      DoctorCommand.self, InitCommand.self, InspectCommand.self, BuildCommand.self,
      EnvCommand.self,
    ]
  )

  /// Parses and runs the command, so that every command exits the same way
  /// (docs/08-interfaces.md §4): ArgumentParser's own outcomes (help, usage errors, an `ExitCode`
  /// a command throws) as it decides, and any other error with its message (and a
  /// `CrampetError`'s hint) on stderr and exit code 2, an environment or config error. Exit code
  /// 1 means failed tests.
  static func main() async {
    do {
      var command = try parseAsRoot()
      if var asyncCommand = command as? any AsyncParsableCommand {
        try await asyncCommand.run()
      } else {
        try command.run()
      }
    } catch let error as ExitCode {
      exit(withError: error)
    } catch  where exitCode(for: error) != .failure {
      // Help, a version or a usage error; ArgumentParser runs help as a command that throws.
      exit(withError: error)
    } catch {
      var output = StandardError()
      let crampet = error as? CrampetError
      print("error: \(crampet?.message ?? error.localizedDescription)", to: &output)
      if let hint = crampet?.hint { print("hint: \(hint)", to: &output) }
      exit(withError: ExitCode(2))
    }
  }
}

/// The process's stderr, for `print(_:to:)`.
struct StandardError: TextOutputStream {
  mutating func write(_ string: String) {
    FileHandle.standardError.write(Data(string.utf8))
  }
}
