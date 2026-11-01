import ArgumentParser
import CrampetDevice
import CrampetEngine
import CrampetExecution
import CrampetPrimitives
import CrampetProjects
import Foundation

/// `crampet run`: runs the project's flows on a simulator, deterministically: no LLM, so no API
/// key (boundary 4). Each option is one of `RunRequest`'s (D51).
struct RunCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "run",
    abstract: "Run the project's flows on a simulator, without AI.",
    discussion: """
      Builds the app and CrampetDriver, boots the simulator crampet.yaml pins in the run's \
      locale, then runs each flow from a fresh launch and prints its steps as they finish. The \
      events and evidence (screenshots, snapshots, crash reports) are in the session's folder, \
      which the summary names. Ctrl-C cancels the run and stops the driver; a second Ctrl-C \
      quits at once. --junit also writes the results as JUnit XML once the run ends, \
      cancelled or not.

      Exit codes: 0 every flow passed; 1 a flow failed; 2 the run couldn't start or go on (the \
      project, an environment, the build, the simulator, the driver); 130 cancelled.
      """)

  @Option(
    name: .customLong("flow"), parsing: .upToNextOption,
    help: ArgumentHelp("Run the flows with these ids (with --tag: either).", valueName: "id"))
  var flows: [FlowID] = []

  @Option(
    name: .customLong("tag"), parsing: .upToNextOption,
    help: ArgumentHelp("Run the flows with one of these tags.", valueName: "tag"))
  var tags: [String] = []

  @Option(
    name: .long,
    help: ArgumentHelp(
      "An environment crampet.yaml declares; its flows' values come from it.", valueName: "name"))
  var env: String?

  @Option(
    name: .customLong("var"), parsing: .upToNextOption,
    help: ArgumentHelp(
      "Give ${vars.NAME} this value, over the environment's.", valueName: "NAME=value"),
    transform: VariableAssignment.init(argument:))
  var variables: [VariableAssignment] = []

  @Option(
    name: .long,
    help: ArgumentHelp(
      "The simulator's language and region, such as de_DE (default: crampet.yaml's, or en_US).",
      valueName: "locale"),
    transform: DeviceLocale.init(argument:))
  var locale: DeviceLocale?

  @Option(
    name: .customLong("device-id"),
    help: ArgumentHelp(
      "Run on this simulator instead of the model crampet.yaml pins.", valueName: "udid"))
  var device: DeviceID?

  @Option(
    name: .long,
    help: ArgumentHelp("What to do with failures; only off for now.", valueName: "mode"))
  var heal = Run.HealMode.off

  @Flag(name: .long, help: "Record the run as one CI started.")
  var ci = false

  @Option(
    name: .customLong("artifacts-dir"),
    help: ArgumentHelp(
      "Write the session's folder here, for CI to upload, instead of Crampet's store.",
      valueName: "dir"),
    completion: .directory)
  var artifactsDirectory: String?

  @Option(
    name: .customLong("junit"),
    help: ArgumentHelp(
      "Also write the run's results here as JUnit XML, one testcase per flow.", valueName: "path"),
    completion: .file(extensions: ["xml"]))
  var junit: String?

  @OptionGroup var project: ProjectOption

  var request: RunRequest {
    RunRequest(
      flows: flows, tags: tags, environment: env,
      variables: Dictionary(variables.map { ($0.name, $0.value) }) { $1 }, locale: locale,
      device: device, heal: heal, trigger: ci ? .ci : .cli,
      artifactsDirectory: artifactsDirectory.map {
        URL(filePath: $0, directoryHint: .isDirectory).absoluteURL
      })
  }

  /// Where `--junit` writes, resolved against the current directory as it is when parsed.
  var junitFile: URL? {
    junit.map { URL(filePath: $0, directoryHint: .notDirectory).absoluteURL }
  }

  func run() async throws {
    // Progress has to reach a CI log as it happens, not when a pipe's buffer fills.
    setvbuf(stdout, nil, _IOLBF, 0)
    let engine = Engine()
    let handle = try await engine.startRun(project.open(with: engine), request)
    print(RunReport(handle).header)
    // A task of its own: Ctrl-C cancels this command (`CrampetCommand.main`), and the events
    // must still be read to the cancelled session's end for the summary.
    let following = Task { await RunReport(handle).following(engine.events(handle.session)) }
    let (report, failure) = await withTaskCancellationHandler {
      await following.value
    } onCancel: {
      // `onCancel` can't await; the cancel ends the stream `following` reads.
      Task { await engine.cancel(handle.session) }
    }
    print(report.summary)
    if let error = report.error { StandardError.report(error) }
    if let failure { StandardError.report(failure) }
    if let junitFile {
      do {
        try report.junit.write(to: junitFile)
      } catch {
        // CI would read a missing report as no tests: a run that passed fails without it.
        StandardError.report(error)
        throw report.exitCode == .success ? ExitCode(2) : report.exitCode
      }
    }
    if report.exitCode != .success { throw report.exitCode }
  }
}

/// `--var NAME=value`.
struct VariableAssignment {
  let name: String
  let value: String

  init(argument: String) throws {
    guard let equals = argument.firstIndex(of: "=") else {
      throw ValidationError("`\(argument)` isn't NAME=value")
    }
    let name = String(argument[..<equals])
    guard name.isVariableName else {
      throw ValidationError(
        """
        `\(name)` isn't a variable name: letters, digits and _, not starting with a digit
        """)
    }
    self.name = name
    value = String(argument[argument.index(after: equals)...])
  }
}

extension DeviceLocale {
  init(argument: String) throws {
    guard let locale = DeviceLocale(rawValue: argument) else {
      throw ValidationError(
        "`\(argument)` isn't a locale: a language code, then a region, such as de_DE")
    }
    self = locale
  }
}

extension FlowID: ExpressibleByArgument {}
extension DeviceID: ExpressibleByArgument {}
extension Run.HealMode: ExpressibleByArgument {
  /// What help and completion offer: Engine runs only `off` until healing exists (M4).
  public static var allValueStrings: [String] { [Self.off.rawValue] }
}
