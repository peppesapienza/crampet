import ArgumentParser
import CrampetDevice
import CrampetEngine
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Foundation

/// `crampet author`: turns a journey in words into a flow, with an agent on a simulator and the
/// human at each review (docs/08-interfaces.md §4). Each option is one of `AuthoringRequest`'s.
struct AuthorCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "author",
    abstract: "Author a flow from a journey in words, with an agent on a simulator.",
    discussion: """
      The Planner turns the intent into a plan to approve. Crampet then builds the app and \
      CrampetDriver, boots the simulator crampet.yaml pins, launches the app from a clean \
      install and runs the flows the plan reuses; the Operator walks the plan through \
      Crampet's device tools, asking when it needs to. Approve the recording, and the flow \
      is written from it without AI, polished by the Synthesiser pass, and run once from a \
      clean launch; then it's saved to .crampet/flows if you say so.

      At each prompt, y approves, other text is your answer or what to change, and q quits \
      without saving. Input can be piped, one reply per line. Ctrl-C cancels the session and \
      stops the driver. The session's events, trace.json and evidence are in its folder, \
      which the header names. Agents run on the user's Claude login unless `crampet auth` \
      says otherwise; `crampet doctor` checks it.

      Exit codes: 0 the flow was saved; 1 the session failed or ended without saving; 2 it \
      couldn't start (the project, an environment, the device, claude); 130 interrupted.
      """)

  @Argument(help: "The user journey, in words.")
  var intent: String

  @Option(
    name: .long,
    help: ArgumentHelp(
      "An environment crampet.yaml declares; the plan's variables and secrets come from it.",
      valueName: "name"))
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
      "Pass this argument to the app on every launch, the flow's included.", valueName: "arg"))
  var launchArguments: [String] = []

  @Option(
    name: .customLong("flow-id"),
    help: ArgumentHelp(
      "Save the flow with this id (default: authored.<the intent's first words>).",
      valueName: "id"))
  var flowID: FlowID?

  @Option(
    name: .long,
    help: ArgumentHelp(
      """
      The model for every agent, or for one role as role=model (planner, operator, \
      synthesizer): an alias such as sonnet, or a model id.
      """,
      valueName: "model"),
    transform: ModelChoice.init(argument:))
  var model: [ModelChoice] = []

  @OptionGroup var project: ProjectOption

  var request: AuthoringRequest {
    var models: [ProjectConfig.AgentRole: String] = [:]
    for choice in model {
      for role in choice.roles { models[role] = choice.model }
    }
    return AuthoringRequest(
      intent: intent, environment: env, device: device, locale: locale,
      launchArguments: launchArguments, flowID: flowID, models: models)
  }

  func run() async throws {
    setvbuf(stdout, nil, _IOLBF, 0)
    let engine = Engine()
    let handle = try await engine.startAuthoring(project.open(with: engine), request)
    print(
      """
      Authoring \(handle.flowID) in session \(handle.session)
      (\(handle.folder.url.path(percentEncoded: false)))
      """)
    let prompter = AuthoringPrompter(
      line: { await StandardInput.line(prompt: "\n\($0)") },
      reply: { try await engine.reply(handle.session, $0) },
      say: { message in
        var output = StandardError()
        print(message, to: &output)
      })
    let (report, failure) = await Self.follow(
      engine.events(handle.session), prompting: prompter,
      cancel: { await engine.cancel(handle.session) })
    if Task.isCancelled {
      // Ctrl-C: the session stops its driver and logs its end even though this task is cancelled.
      await Task { await engine.cancel(handle.session) }.value
      throw CancellationError()
    }
    print("", report.summary, separator: "\n")
    if let error = report.error { StandardError.report(error) }
    if let failure { StandardError.report(failure) }
    if report.exitCode != .success { throw report.exitCode }
  }

  /// Prints the session's events to their end and asks at each one it waits on; a quit cancels
  /// it. Returns the report and why the stream ended early, if it did.
  static func follow(
    _ entries: AsyncThrowingStream<SessionEntry, any Error>, prompting prompter: AuthoringPrompter,
    cancel: () async -> Void
  ) async -> (AuthoringReport, (any Error)?) {
    var report = AuthoringReport()
    do {
      for try await entry in entries {
        for line in report.record(entry) { print(line) }
        if report.awaitsReply, await prompter.ask(report) == .quit {
          await cancel()
        }
      }
      return (report, nil)
    } catch {
      return (report, error)
    }
  }
}

/// `--model sonnet` for every role, or `--model operator=haiku` for one.
struct ModelChoice: Hashable {
  static let roles: [ProjectConfig.AgentRole] = [.planner, .operator, .synthesizer]

  let roles: [ProjectConfig.AgentRole]
  let model: String

  init(argument: String) throws {
    guard let equals = argument.firstIndex(of: "=") else {
      guard !argument.isEmpty else { throw ValidationError("--model needs a model") }
      (roles, model) = (Self.roles, argument)
      return
    }
    let name = String(argument[..<equals])
    guard let role = ProjectConfig.AgentRole(rawValue: name), Self.roles.contains(role) else {
      throw ValidationError(
        """
        `\(name)` isn't a role that authors: \(Self.roles.map(\.rawValue).joined(separator: ", "))
        """)
    }
    let model = String(argument[argument.index(after: equals)...])
    guard !model.isEmpty else { throw ValidationError("`\(name)=` needs a model") }
    (roles, self.model) = ([role], model)
  }
}
