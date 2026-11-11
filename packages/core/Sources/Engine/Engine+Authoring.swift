import CrampetAgents
import CrampetAuthoring
import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import CrampetSecrets
import Foundation

// Authoring sessions (docs/03-domain-model.md, Authoring session; D50): `startAuthoring` checks
// what it's asked for and starts the session, which plans, explores and synthesizes on its own and
// waits for the human's `reply` at each review. It's followed with `events` and stopped with
// `cancel`, as a run is. Only Agents runs `claude` (boundary 3): Engine hands it the tool
// session's URL and token.

extension Engine {
  /// Starts authoring a flow for `request.intent`, and returns once its start is logged. What it
  /// asks for is checked first, so a session that can't start throws here and leaves none.
  ///
  /// - Throws: `INVALID_ARGS` for an empty intent, an unknown environment, or a flow id that
  ///   isn't one or is taken; `CONFIG_INVALID` when `crampet.yaml` pins no device or an invalid
  ///   one, or the environment's file isn't dotenv; `FLOW_INVALID` when the project's flows don't
  ///   read; `UNSUPPORTED` for a platform Crampet can't run yet; `AGENT_BACKEND_UNAVAILABLE` when
  ///   `claude` can't be found; `STORAGE_FAILED` when the session's log can't be written.
  public func startAuthoring(_ project: Project, _ request: AuthoringRequest) async throws
    -> AuthoringHandle
  {
    guard let platform = project.config.targets.platforms.first else {
      throw CrampetError(code: .configInvalid, message: "crampet.yaml has no target to run")
    }
    let target = try project.config.targets.target(for: platform)
    let adapters = try self.adapters.on(platform)
    let device = try DeviceSpec(
      simulator: request.device, locale: request.locale, config: project.config.device)
    let library = try await library(of: project)
    let flowID = try request.flowID.map(library.checkNew) ?? library.newID(for: request.intent)
    let declared = try request.environment.map { try project.config.environment(named: $0) }
    let file = try request.environment.map { try self.file(of: $0, in: project) }
    let values = try file.map { try ProjectVariables(file: $0, environment: environment).values() }
    let provider = ProjectSecrets(file: file, environment: environment)
    // Read once: what the Operator types is what the log redacts (D43).
    let secrets = try provider.values()
    let backend = try await agentBackend()

    let id = SessionID()
    let (authoring, started) = try AuthoringSession.start(
      id: id, projectID: project.id, intent: request.intent, flows: Set(library.flows.map(\.id)))
    let folder = SessionStore(location: configuration.store).folder(for: id, of: project.id)
    let session = try LiveSession(id: id, folder: folder, secrets: secrets)
    let control = AuthoringControl(
      log: session, session: authoring, flowID: flowID, environment: request.environment,
      save: { [self] flow in try await saveAuthored(flow, in: project) })
    try await control.started(started)
    self.started.start(session)
    self.authoring[id] = control

    let header = Synthesizer.Header(
      id: flowID, name: request.intent.flowName, intent: request.intent,
      launch: try AppLaunch(
        clearState: true, arguments: request.launchArguments.map(Template.init(literal:))))
    let pipeline = AuthoringPipeline(
      control: control, project: project, request: request, library: library, header: header,
      device: device, appID: target.appID, platform: platform, adapters: adapters, engine: self,
      backend: backend,
      scratch: configuration.store.appending(
        path: "agents/\(id)", directoryHint: .isDirectory),
      values: values ?? [:], names: (declared?.vars ?? [], declared?.secrets ?? []),
      secrets: provider,
      variables: Variables(
        values: values ?? [:], runID: id.description,
        timestamp: Date.now.formatted(.runTimestamp), platform: platform,
        secret: { name in
          if let value = secrets[name] { return value }
          return try await provider.secret(name)
        }),
      redaction: SecretRedaction(secrets))
    await session.start { await pipeline.execute() }
    return AuthoringHandle(session: id, folder: SessionFiles(folder), flowID: flowID)
  }

  /// Gives a running authoring session the human's reply to what it waits for, and returns once
  /// the reply is logged; `.save` returns once the flow is written.
  ///
  /// - Throws: `INVALID_ARGS` for a session this engine isn't authoring, and for a reply its
  ///   state doesn't take (an approval with a question unanswered, a save before verification),
  ///   which changes nothing; `FLOW_INVALID` when the draft can't be saved; `STORAGE_FAILED`.
  public func reply(_ session: SessionID, _ reply: AuthoringReply) async throws {
    guard let control = authoring[session] else {
      throw CrampetError(
        code: .invalidArguments, message: "There's no authoring session \(session) running",
        hint: "Start one with `startAuthoring`; one that ended takes no replies")
    }
    try await control.reply(reply)
  }

  /// The backend the agents run on: the adapters' (a test's), else `claude` as configured.
  nonisolated func agentBackend() async throws -> any AgentBackend {
    if let agents = adapters.agents { return agents }
    return try await claudeSetup.cli()
  }

  /// Writes an authored flow as a new one, and returns its path under `.crampet/flows`.
  @concurrent
  nonisolated func saveAuthored(_ flow: Flow, in project: Project) async throws -> String {
    // Another session, or the human, may have saved one with this id since the session started.
    let library = try await library(of: project)
    _ = try library.checkNew(flow.id)
    let path = try library.saving(flow).path
    try project.folder.checkExists()
    try await project.folder.flows.save(flow)
    return path
  }
}

extension FlowLibrary {
  /// `id`, when no flow has it.
  ///
  /// - Throws: `INVALID_ARGS` for an id that isn't one or is taken: saving would replace that flow.
  fileprivate func checkNew(_ id: FlowID) throws -> FlowID {
    guard id.isWellFormed else {
      throw CrampetError(
        code: .invalidArguments, message: "`\(id)` isn't a flow id",
        hint: "Use dot-separated names of letters, digits, `-` and `_`, such as auth.login")
    }
    guard !flows.contains(where: { $0.id == id }) else {
      throw CrampetError(
        code: .invalidArguments, message: "The project already has a flow `\(id)`",
        hint: "Choose another id; editing a flow is the Flows screen's")
    }
    return id
  }

  /// `authored.<the intent's first words>`, numbered when a flow has it already.
  fileprivate func newID(for intent: String) -> FlowID {
    let words = intent.lowercased()
      .folding(options: .diacriticInsensitive, locale: nil)
      .split { !($0.isASCII && ($0.isLetter || $0.isNumber)) }
      .prefix(6)
    let base = "authored.\(words.isEmpty ? "flow" : words.joined(separator: "-"))"
    let taken = Set(flows.map(\.id.rawValue))
    var candidate = base
    var number = 1
    while taken.contains(candidate) {
      number += 1
      candidate = "\(base)-\(number)"
    }
    return FlowID(rawValue: candidate)
  }
}

extension String {
  /// A flow's `name` from its intent: its first line, at most 80 characters.
  fileprivate var flowName: String {
    let line = split(whereSeparator: \.isNewline).first.map(String.init) ?? self
    let trimmed = line.trimmingCharacters(in: .whitespaces)
    return trimmed.count > 80 ? String(trimmed.prefix(79)) + "…" : trimmed
  }
}
