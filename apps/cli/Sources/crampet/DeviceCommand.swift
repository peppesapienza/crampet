import ArgumentParser
import CrampetDevice
import CrampetEngine
import CrampetPrimitives
import Foundation

/// `crampet device`: the device tools an agent drives an app with, called by hand at a prompt.
/// An interactive session rather than one command per call, because a ref (`e3`) only means
/// something to the session that handed it out (docs/08-interfaces.md §4).
struct DeviceCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "device",
    abstract: "Drive the app on a simulator by hand with the agent's device tools.",
    discussion: """
      Builds the app and CrampetDriver, boots the simulator crampet.yaml pins, installs and \
      launches the app, then reads one tool call per line and prints the result as an agent \
      would see it:

        observe
        tap {"ref":"e3"}
        scroll direction=down
        screenshot            (saved to a file; its path is printed)
        tools                 (the tools)
        help tap              (a tool's arguments)
        quit

      Arguments are a JSON object or name=value pairs. Refs come from the latest screen the \
      session showed and stay valid across calls. Input can be piped, one call per line. \
      Ctrl-C stops the driver and exits; the simulator stays booted.

      Exit codes: 0 quit; 2 the session couldn't start; 130 interrupted.
      """)

  @Option(
    name: .long,
    help: ArgumentHelp(
      "An environment crampet.yaml declares; fill_secret reads its secrets.", valueName: "name"))
  var env: String?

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
      "Use this simulator instead of the model crampet.yaml pins.", valueName: "udid"))
  var device: DeviceID?

  @Option(
    name: .customLong("launch-arg"), parsing: .unconditionalSingleValue,
    help: ArgumentHelp(
      "Pass this argument to the app on every launch, such as -crampetSkipLogin.",
      valueName: "arg"))
  var launchArguments: [String] = []

  @OptionGroup var project: ProjectOption

  var request: DeviceRequest {
    DeviceRequest(
      device: device, locale: locale, environment: env, launchArguments: launchArguments)
  }

  func run() async throws {
    setvbuf(stdout, nil, _IOLBF, 0)
    let engine = Engine()
    let project = try await project.open(with: engine)
    print("Preparing the device: building, booting, installing…")
    let bench = try await engine.openDevice(project, request)
    print(
      """
      Ready on \(bench.device.name) (\(bench.device.osName) \(bench.device.osVersion)), \
      \(bench.appID). Type `tools`, `help <tool>` or `quit`.
      """)
    do {
      try await prompt(bench)
    } catch {
      // The driver gets its shutdown request and grace period even when Ctrl-C cancelled us.
      await Task { await bench.stop() }.value
      throw error
    }
    await bench.stop()
  }

  private func prompt(_ bench: DeviceWorkbench) async throws {
    while let line = await StandardInput.line(prompt: "crampet> ") {
      try Task.checkCancellation()
      do {
        switch try DeviceInput(line: line) {
        case .empty: continue
        case .quit: return
        case .tools: print(bench.tools.listing)
        case .help(let tool): print(try bench.tools.help(for: tool))
        case .call(let tool, let arguments):
          let result = try await bench.call(tool, arguments: arguments)
          try Task.checkCancellation()
          if result.isError {
            var output = StandardError()
            print("error: \(result.shown)", to: &output)
          } else {
            print(result.shown)
          }
        }
      } catch let error as CrampetError {
        StandardError.report(error)
      }
    }
  }
}

extension DeviceToolResult {
  /// What the command prints: the text, then where the picture was saved.
  var shown: String {
    guard let image else { return text }
    return "\(text)\nSaved to \(image.path(percentEncoded: false))"
  }
}

extension [DeviceWorkbench.Tool] {
  var listing: String {
    let width = map(\.name.count).max() ?? 0
    return map { tool in
      let summary = tool.description.split(separator: ".").first.map(String.init) ?? ""
      let name = tool.name.padding(toLength: width, withPad: " ", startingAt: 0)
      return "\(name)  \(summary.split(whereSeparator: \.isNewline).joined(separator: " "))"
    }.joined(separator: "\n")
  }

  /// A tool's description and argument schema.
  func help(for name: String?) throws -> String {
    guard let name else {
      return
        "Type a tool and its arguments: tap {\"ref\":\"e3\"} or tap ref=e3. `tools` lists them."
    }
    guard let tool = first(where: { $0.name == name }) else {
      throw CrampetError(
        code: .invalidArguments, message: "There is no tool `\(name)`",
        hint: "The tools are \(map(\.name).joined(separator: ", "))")
    }
    return "\(tool.description)\n\(tool.inputSchema)"
  }
}

/// Standard input, a line at a time.
enum StandardInput {
  /// The next line typed, after showing `prompt`; `nil` at the end of input, or once cancelled.
  static func line(prompt: String) async -> String? {
    let (stream, continuation) = AsyncStream.makeStream(of: String?.self)
    // `readLine` blocks and can't be cancelled: it gets a thread of its own, and a cancel just
    // stops waiting for it (the process is about to exit).
    DispatchQueue.global().async {
      print(prompt, terminator: "")
      fflush(stdout)
      continuation.yield(readLine())
      continuation.finish()
    }
    return await withTaskCancellationHandler {
      for await line in stream { return line }
      return nil
    } onCancel: {
      continuation.finish()
    }
  }
}
