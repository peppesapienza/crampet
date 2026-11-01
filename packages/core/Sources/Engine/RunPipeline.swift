import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation

/// A run session's work, once `startRun` has checked its inputs (docs/03-domain-model.md, Run
/// session): `building` the app and the driver, `preparingDevice` (boot in the run's locale,
/// install, start the driver), then `runStarted` and `executing` each flow with `Runner`, and a
/// terminal state. No LLM anywhere (boundary 4).
///
/// The log comes first: each event is recorded, then the index is written from it, with the
/// entry's time (D37). The run is in the index only from `runStarted`, once the device is ready.
struct RunPipeline: Sendable {
  let run: RunID
  let project: Project
  let request: RunRequest
  let library: FlowLibrary
  let flows: [Flow]
  /// The canonical text of every flow the run can reach (D46), by id.
  let texts: [FlowID: String]
  let device: DeviceSpec
  let appID: String
  let variables: Variables
  /// The run's secrets, which the driver's log hides as the session's events do (D43).
  let redaction: SecretRedaction
  let platform: Platform
  let adapters: Engine.PlatformAdapters
  let engine: Engine
  let runs: any RunRepository
  let session: RunSession

  /// Runs the session to its end, whatever happens; cancelling the task ends it `cancelled`.
  func execute() async {
    var driver: (any LaunchedDriver)?
    var isRecorded = false
    let state: SessionState
    let failure: CrampetError?
    do {
      try await prepareAndRun(driver: &driver, isRecorded: &isRecorded)
      (state, failure) = (.completed, nil)
    } catch is CancellationError {
      (state, failure) = (.cancelled, nil)
    } catch {
      (state, failure) = (.error, CrampetError(wrapping: error))
    }
    // Cleanup outlives the run's cancellation: the driver gets its shutdown request and grace
    // period, and the end is still logged and indexed.
    let (started, recorded) = (driver, isRecorded)
    await Task {
      await session.deviceStopped()
      await started?.stop()
      await finish(state, failure, recorded: recorded)
    }.value
  }

  private func prepareAndRun(driver started: inout (any LaunchedDriver)?, isRecorded: inout Bool)
    async throws
  {
    let lifecycle = adapters.devices
    let log = session.folder.artifacts.appending(path: "driver.log")
    let prepared = try await engine.prepareDevice(
      of: project, platform: platform, spec: device, driverLog: log, redaction: redaction,
      building: { try await record(.stateChanged(state: .building, error: nil)) },
      preparingDevice: { try await record(.stateChanged(state: .preparingDevice, error: nil)) })
    let (info, build, driver) = (prepared.info, prepared.build, prepared.driver)
    let id = info.id
    started = driver
    await session.deviceUp(driver.ui)
    try await record(.artifactCreated(path: "driver.log"))

    let setup = Run.Setup(
      platform: platform, deviceName: info.name, osName: info.osName, osVersion: info.osVersion,
      locale: device.locale, build: build.fingerprint, revision: nil, trigger: request.trigger,
      environment: request.environment, healMode: request.heal)
    let started = try await record(
      .runStarted(
        runID: run, projectID: project.id, setup: setup,
        flows: texts.sorted { $0.key < $1.key }.map { SessionEvent.FlowText(id: $0, text: $1) }))
    try await runs.insert(
      Run(
        id: run, projectID: project.id, sessionID: session.id, setup: setup, startedAt: started.at))
    isRecorded = true

    try await record(.stateChanged(state: .executing, error: nil))
    let runner = Runner(
      app: AppUnderTest(appID: appID, build: build.artifact), device: id, lifecycle: lifecycle,
      flows: library, configuration: Runner.Configuration(project.config))
    for flow in flows {
      try Task.checkCancellation()
      try await self.run(flow, with: runner, driver: driver)
      if await driver.hasExited() {
        throw CrampetError(
          code: .driverUnavailable, message: "The driver exited during `\(flow.id)`",
          hint: "Its log is \(log.path(percentEncoded: false))")
      }
    }
  }

  /// Runs one flow on a fresh device session, then writes its evidence (D30) and its result.
  private func run(_ flow: Flow, with runner: Runner, driver: any LaunchedDriver) async throws {
    try await record(.runFlowStarted(flowID: flow.id))
    let deviceSession = DeviceSession(appID: appID, driver: driver.ui)
    let result = try await loggingSteps { events in
      try await runner.run(flow, on: deviceSession, variables: variables, events: events)
    }
    let evidence = result.evidenceFiles
    try session.folder.write(evidence)
    for file in evidence { try await record(.artifactCreated(path: file.path)) }
    let finished = try await record(.runFlowFinished(result: SessionEvent.FlowRecord(result)))
    try await runs.append(result, flows: texts, finishedAt: finished.at, to: run)
  }

  /// Runs `body` with a callback that records the runner's step events in order, and returns once
  /// they're all recorded.
  private func loggingSteps(
    _ body: (@escaping @Sendable (RunEvent) -> Void) async throws -> RunResult
  ) async throws -> RunResult {
    // The runner reports synchronously; the stream keeps its order for the log, which is async.
    let (events, continuation) = AsyncStream.makeStream(of: RunEvent.self)
    defer { continuation.finish() }
    return try await withThrowingTaskGroup(of: Void.self) { group in
      group.addTask {
        for await event in events { try await record(SessionEvent(event)) }
      }
      let result = try await body { continuation.yield($0) }
      continuation.finish()
      try await group.waitForAll()
      return result
    }
  }

  /// Logs the terminal state and, when the run is in the index, its end at the same time; then
  /// ends the session's streams, with the error when either couldn't be written.
  private func finish(_ state: SessionState, _ error: CrampetError?, recorded: Bool) async {
    let failure: (any Error)?
    do {
      let entry = try await record(.stateChanged(state: state, error: error))
      if recorded { try await runs.finish(run, status: Run.Status(state), at: entry.at) }
      failure = nil
    } catch {
      failure = error
    }
    // Before the streams end, so a caller that has seen its stream end finds the session dropped;
    // `events` replays the log in between, which has its last entry. A log without one stays with
    // its session, whose replay just ends: read from the folder, it would look abandoned.
    if failure == nil { await engine.drop(session) }
    await session.end(failure)
  }

  @discardableResult
  private func record(_ event: SessionEvent) async throws -> SessionEntry {
    try await session.record(event)
  }
}

extension SessionEvent {
  init(_ event: RunEvent) {
    self =
      switch event {
      case .stepStarted(let path, let flowID, let intent):
        .runStepStarted(path: path, flowID: flowID, intent: intent)
      case .stepFinished(let step):
        .runStepResult(step: StepRecord(step))
      }
  }
}

extension Run.Status {
  /// The status of a run whose session ended in `state`, a terminal one.
  init(_ state: SessionState) {
    self =
      switch state {
      case .completed: .completed
      case .cancelled: .cancelled
      case .error, .abandoned, .queued, .building, .preparingDevice, .executing: .error
      }
  }
}
