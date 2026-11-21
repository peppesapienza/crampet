import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import CrampetSecrets
import Foundation

// Run sessions (docs/03-domain-model.md, Run session): `startRun` checks what it's asked for and
// queues the session; the session builds, prepares the device and runs its flows on its own,
// recording each step in its event log, which `events` streams. Deterministic: no LLM, so no API
// key is needed (boundary 4).

extension Engine {
  /// Starts a run of the project's flows that `request` selects, and returns once it's queued.
  /// What it asks for is checked first, so a run that can't start throws here and leaves no
  /// session.
  ///
  /// - Throws: `INVALID_ARGS` for an unknown flow, tag or environment, a flow named by id that
  ///   can't run in the environment, a `${vars.…}` without a value, or no flow to run;
  ///   `CONFIG_INVALID` when `crampet.yaml` pins no device or an invalid one; `FLOW_INVALID` when
  ///   the flows don't read as a set; `UNSUPPORTED` for a heal mode other than `off` or a platform
  ///   Crampet can't run yet;
  ///   `STORAGE_FAILED` when the index or the session's log can't be written.
  public func startRun(_ project: Project, _ request: RunRequest) async throws -> RunHandle {
    guard request.heal == .off else {
      throw CrampetError(
        code: .unsupported, message: "Healing isn't available yet", hint: "Run with --heal off")
    }
    // One target per project until Android (ADR-0008): `crampet.yaml` always has one.
    guard let platform = project.config.targets.platforms.first else {
      throw CrampetError(code: .configInvalid, message: "crampet.yaml has no target to run")
    }
    let target = try project.config.targets.target(for: platform)
    let adapters = try self.adapters.on(platform)
    let device = try DeviceSpec(running: request, config: project.config.device)
    let library = try await library(of: project)
    let selection = try library.selecting(
      ids: request.flows, tags: request.tags, environment: request.environment)
    guard !selection.flows.isEmpty else {
      throw CrampetError(
        code: .invalidArguments,
        message: selection.skipped.isEmpty
          ? "The project has no flows" : "None of the selected flows can run in this environment")
    }

    let file = try request.environment.map { try self.file(of: $0, in: project) }
    let values = try file.map { try ProjectVariables(file: $0, environment: environment).values() }
    let provider = ProjectSecrets(file: file, environment: environment)
    // Read once: what a step types is the value the log redacts (D43).
    let secrets = try provider.values()
    let run = RunID()
    let variables = Variables(
      values: (values ?? [:]).merging(request.variables) { $1 }, runID: run.description,
      timestamp: Date.now.formatted(.runTimestamp), platform: platform,
      secret: { name in
        if let value = secrets[name] { return value }
        return try await provider.secret(name)
      })
    try variables.check(selection.flows, in: library)

    // `runs.project_id` refers to the project's row: unlike opening, a run fails without it.
    let index = try index()
    try await SQLiteProjectRepository(store: index).record(
      project.id, root: project.root, at: .now)

    let id = SessionID()
    let store =
      request.artifactsDirectory.map(SessionStore.init(redirectedTo:))
      ?? SessionStore(location: configuration.store)
    let session = try LiveSession(
      id: id, folder: store.folder(for: id, of: project.id), secrets: secrets)
    try await session.record(.stateChanged(state: .queued, error: nil))
    try await session.record(
      .runSelected(
        flows: selection.flows.map(\.id),
        skipped: selection.skipped.map(SessionEvent.SkippedFlow.init)
      ))
    // Called flows too: the lint counts a `runFlow` as a check because its flow is linted (O9).
    let reached = Set(library.reachable(from: selection.flows).map(\.id))
    for warning in library.warnings where reached.contains(warning.flowID) {
      try await session.record(.log(level: .warning, message: "\(warning)"))
    }
    started.start(session)
    let pipeline = RunPipeline(
      run: run, project: project, request: request, library: library, flows: selection.flows,
      texts: Dictionary(
        uniqueKeysWithValues: library.reachable(from: selection.flows).map { ($0.id, $0.yaml) }),
      device: device, appID: target.appID, variables: variables,
      redaction: SecretRedaction(secrets), platform: platform, adapters: adapters, engine: self,
      runs: SQLiteRunRepository(store: index), session: session)
    await session.start { await pipeline.execute() }
    return RunHandle(
      session: id, run: run, folder: SessionFiles(session.folder), flows: selection.flows.map(\.id),
      skipped: selection.skipped)
  }

  /// The events of a session, from number `seq` (counting from 1). One this engine is running has
  /// those it has recorded, then each one as it's recorded, until the one that ends it. Any other,
  /// one it ran or a past session of the index (`sessions(of:)`), is served from its folder. Ends
  /// throwing `INVALID_ARGS` for a session that is neither, and `STORAGE_FAILED` when its log
  /// can't be read.
  public func events(_ session: SessionID, from seq: Int = 1) async
    -> AsyncThrowingStream<SessionEntry, any Error>
  {
    guard let running = started.running(session) else {
      return await pastEvents(session, from: seq)
    }
    return await running.events(from: seq)
  }

  /// Lets go of a session that ended, which then takes no more replies. Once its terminal entry
  /// is in its log (`ended`) only its folder is kept: an engine kept open across many runs (the
  /// app) holds neither the sessions nor their secrets. A log without one stays with its session,
  /// whose replay just ends; read from the folder, it would look abandoned.
  func drop(_ session: LiveSession, ended: Bool = true) {
    authoring[session.id] = nil
    if ended { started.end(session) }
  }

  /// The entries of a session from its folder on disk, from number `seq`: a past session, one
  /// another engine ran, or a copied log, which `events` can't serve. A running session's log may
  /// still grow; follow that one with `events`.
  ///
  /// - Parameter folder: the session's folder, which holds its `events.ndjson`.
  /// - Throws: `STORAGE_FAILED` when the log can't be read.
  public static func recordedEvents(inSession folder: URL, from seq: Int = 1) throws
    -> [SessionEntry]
  {
    try EventLog<SessionEvent>.entries(at: SessionFolder(url: folder).events, from: seq)
  }

  /// Whether a process is writing the log in `folder` right now: the lock of its session is held.
  /// A log that isn't being written and has no terminal entry is one whose process died.
  public static func isWriting(inSession folder: URL) -> Bool {
    SessionLock.probe(at: SessionFolder(url: folder).lock) == .held
  }

  /// Stops a session and returns once it has ended `cancelled`, its driver and every process it
  /// started stopped. Does nothing for a session that has ended or that this engine didn't start.
  public func cancel(_ session: SessionID) async {
    await started.running(session)?.cancel()
  }
}

extension DeviceSpec {
  /// The device a run uses: the request's simulator, or the model `crampet.yaml` pins, in the
  /// request's locale, or the config's (D29).
  ///
  /// - Throws: `CONFIG_INVALID` when the config pins no model and the request names no simulator,
  ///   or when its locale or runtime isn't one.
  fileprivate init(running request: RunRequest, config: ProjectConfig.Device) throws {
    try self.init(simulator: request.device, locale: request.locale, config: config)
  }

  /// The same for any use case that boots one: `id` if given, else the pinned model.
  init(simulator id: DeviceID?, locale: DeviceLocale?, config: ProjectConfig.Device) throws {
    let locale = try locale ?? DeviceLocale(config)
    if let id {
      self.init(id: id, locale: locale)
    } else if let pinned = try DeviceSpec(iOS: config), let model = pinned.model {
      self.init(model: model, osVersion: pinned.osVersion, locale: locale)
    } else {
      throw CrampetError(
        code: .configInvalid, message: "crampet.yaml names no iOS simulator to run on",
        hint: "Set device.ios.model, such as iPhone 17")
    }
  }
}

extension FormatStyle where Self == Date.ISO8601FormatStyle {
  /// `${run.timestamp}`: `20261017T091200Z`, UTC, to the second, without separators so it fits in
  /// an email address or a name.
  static var runTimestamp: Date.ISO8601FormatStyle {
    .iso8601.year().month().day().dateSeparator(.omitted).time(includingFractionalSeconds: false)
      .timeSeparator(.omitted)
  }
}
