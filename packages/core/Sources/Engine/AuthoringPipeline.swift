import CrampetAgentTools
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

/// An authoring session's work, once `startAuthoring` has checked its inputs
/// (docs/03-domain-model.md, Authoring session): it acts in each state the session is in and
/// feeds the result to `AuthoringControl`, and waits in the states that wait for the human.
///
/// - `planning`: the Planner, with the project's flows and the environment's names.
/// - `preparing`: the build and the device as a run's, then the app's clean launch and the plan's
///   reused flows with `Runner`, then one tool session for the Operator.
/// - `exploring`: one Operator turn; its trace is logged as it's recorded and kept in
///   `trace.json`.
/// - `synthesizing`: the `Synthesizer`'s draft, polished by the Synthesiser pass.
/// - `verifying`: `defaults.verificationRuns` runs of the draft in a row, each from a clean
///   launch, up to the first that fails.
///
/// The driver and the tool server are stopped at the end, whatever happens.
struct AuthoringPipeline: Sendable {
  let control: AuthoringControl
  let project: Project
  let request: AuthoringRequest
  let library: FlowLibrary
  let header: Synthesizer.Header
  let device: DeviceSpec
  let appID: String
  let platform: Platform
  let adapters: Engine.PlatformAdapters
  let engine: Engine
  let backend: any AgentBackend
  /// Where the agents' working directories go.
  let scratch: URL
  /// The environment's `${vars}` and the names of its variables and secrets.
  let values: [String: String]
  let names: (vars: [String], secrets: [String])
  let secrets: any SecretProvider
  let variables: Variables
  /// The environment's secrets, which the driver's log hides as the session's events do (D43).
  let redaction: SecretRedaction

  var session: LiveSession { control.log }

  /// What the cleanup stops, once it's started.
  struct Held {
    var driver: (any LaunchedDriver)?
    var tools: AgentToolServer?
    var trace: TraceLog?
  }

  /// Runs the session to its end, whatever happens; cancelling the task ends it `cancelled`.
  func execute() async {
    var held = Held()
    let failure: CrampetError?
    do {
      try await drive(&held)
      failure = nil
    } catch is CancellationError {
      failure = nil
    } catch {
      failure = CrampetError(wrapping: error)
    }
    // Cleanup outlives the session's cancellation, as a run's does: the driver gets its shutdown
    // request and grace period, and the end is still logged.
    let stopping = held
    await Task {
      await session.deviceStopped()
      await stopping.driver?.stop()
      await stopping.tools?.stop()
      var ending: (any Error)?
      do {
        try await stopping.trace?.save()
        try await control.end(failure)
      } catch {
        ending = error
      }
      await engine.drop(session, ended: ending == nil)
      await session.end(ending)
    }.value
  }

  private func drive(_ held: inout Held) async throws {
    var wakeUps = control.replies.makeAsyncIterator()
    var exploration: Exploration?
    var synthesis = Synthesis()
    while true {
      try Task.checkCancellation()
      let current = await control.session
      do {
        switch current.state {
        case .planning:
          let plan = try await planner.plan(
            PlanRequest(
              intent: current.intent, flows: library.summaries, vars: names.vars,
              secrets: names.secrets, revision: await control.takeRevision()))
          try await control.apply(.planned(plan))

        case .awaitingPlanReview, .needsInput, .awaitingReview, .awaitingSave:
          // A wake-up with the state unchanged just waits again; none means cancelled.
          guard await wakeUps.next() != nil else { throw CancellationError() }

        case .preparing:
          guard let plan = current.plan else { throw CrampetError.lost("plan") }
          let prepared = try await prepare(plan, &held)
          exploration = prepared
          held.trace = prepared.trace
          await control.exploring(with: prepared.tools.dangerousLabels, from: plan)
          try await control.apply(.prepared)

        case .exploring:
          guard let exploration else { throw CrampetError.lost("device") }
          guard let turn = await control.takeTurn() else {
            throw CrampetError.lost("Operator's next turn")
          }
          if case .feedback = turn, let plan = current.plan {
            // A rejected recording starts over where the reused flows leave the app, so the draft
            // is the new walk only, not the rejected one with the agent's corrections after it.
            try await launch(
              plan, with: exploration.runner, relauncher: exploration.relauncher,
              on: exploration.device)
            await exploration.trace.restart()
          }
          switch try await exploration.explore(turn, in: current.id) {
          case .asked(let question):
            try await control.asked(question)
          case .finished(let report):
            try await control.apply(.explored(report))
          }

        case .synthesizing:
          guard let exploration, let plan = current.plan, let report = current.report else {
            throw CrampetError.lost("recording")
          }
          let draft = try await synthesis.next(
            after: current.synthesisAttempts, plan: plan, report: report,
            trace: exploration.trace.trace, pipeline: self)
          try await control.apply(draft)

        case .verifying:
          guard let exploration, let draft = current.draft else {
            throw CrampetError.lost("draft")
          }
          let verified = try await verify(
            draft, attempt: current.synthesisAttempts, on: exploration)
          if case .verificationFailed(let error) = verified { synthesis.failed(error) }
          try await control.apply(verified)

        case .done, .failed, .cancelled:
          return
        }
      } catch let error as CrampetError {
        // An agent, the device or the log: the session fails with it, and `end` has nothing to do.
        try await control.apply(.fail(error))
      }
    }
  }
}

// MARK: - Planning

extension AuthoringPipeline {
  var planner: PlannerAgent {
    PlannerAgent(
      backend: backend, model: model(.planner, AgentRole.planner.defaultModel),
      scratchDirectory: scratch)
  }

  /// The role's model: `--model`, then `agents.<role>.model`, then its default (D12).
  func model(_ role: ProjectConfig.AgentRole, _ fallback: ClaudeModel) -> ClaudeModel {
    ClaudeModel(
      rawValue: request.models[role] ?? project.config.agents[role].model ?? fallback.rawValue)
  }
}

// MARK: - Preparing

extension AuthoringPipeline {
  /// The device, the app where the plan's reused flows leave it, and the Operator on one tool
  /// session over it.
  private func prepare(_ plan: Plan, _ held: inout Held) async throws -> Exploration {
    if let name = plan.vars.first(where: { values[$0] == nil }) {
      throw CrampetError(
        code: .invalidArguments, message: "${vars.\(name)} has no value",
        hint: "Set it in .crampet/env/\(request.environment ?? "<env>").env or as an env var")
    }
    let driverLog = session.folder.artifacts.appending(path: "driver.log")
    let prepared = try await engine.prepareDevice(
      of: project, platform: platform, spec: device, driverLog: driverLog, redaction: redaction)
    held.driver = prepared.driver
    await session.deviceUp(prepared.driver.ui)
    try await session.record(.artifactCreated(path: "driver.log"))

    let id = prepared.info.id
    let lifecycle = adapters.devices
    let runner = Runner(
      app: AppUnderTest(appID: appID, build: prepared.build.artifact), device: id,
      lifecycle: lifecycle, flows: library, configuration: Runner.Configuration(project.config))
    let deviceSession = DeviceSession(appID: appID, driver: prepared.driver.ui)
    let relauncher = LifecycleRelauncher(
      lifecycle: lifecycle, device: id, appID: appID, build: prepared.build.artifact,
      arguments: request.launchArguments)
    try await launch(plan, with: runner, relauncher: relauncher, on: deviceSession)

    var known: [String: String] = [:]
    for name in plan.secrets { known[name] = try await secrets.secret(name) }
    let scope = SecretScope(known: known)
    let recorder = TraceRecorder(scope: scope)
    let tools = DeviceTools(
      session: deviceSession, relauncher: relauncher, secrets: secrets, scope: scope,
      recorder: recorder, dangerousLabels: DangerousLabels(project.config.dangerousLabels))
    let budget = ToolBudget(project.config.agents[.operator].budget ?? .authoring)
    let server = AgentToolServer()
    held.tools = server
    let endpoint = try await server.openSession(try tools.tools(), scope: scope, budget: budget)
    let trace = TraceLog(recorder: recorder, session: session) { entry in
      // Half the screen's pixels, as the mirror's focus view: one capture, ~100 ms (spike #134);
      // the secret check reads the action's own snapshot.
      await tools.screenshot(scale: 0.5, afterEntry: entry)?.jpeg
    }
    let model = model(.operator, AgentRole.operator.defaultModel)
    let agent = OperatorAgent(
      backend: backend, model: model,
      tools: ClaudeCodeCLI.Turn.MCPServer(url: endpoint.url, token: endpoint.token),
      scratchDirectory: scratch,
      // Past the tool layer's limits, so the agent has room to call `finish` (D38).
      maxBudgetUSD: budget.budget.maxUSD * 1.2, maxTurns: budget.budget.maxTurns + 10,
      variables: values.filter { plan.vars.contains($0.key) },
      host: OperatorAgent.Host(
        outcome: { _ in tools.takeTurnEnd().map(ExplorationOutcome.init) },
        spent: { [session] _, spend in
          budget.add(turns: spend.turns, usd: spend.usd)
          // Narration: a log that can't be written fails the session at its next event.
          _ = try? await session.record(
            .agentSpent(role: "operator", turns: spend.turns, costUSD: spend.usd))
        },
        event: { [session] _, event in
          await Self.narrate(event, model: model, to: session, trace: trace)
        }))
    return Exploration(
      agent: agent, tools: tools, budget: budget, trace: trace, runner: runner,
      relauncher: relauncher, device: deviceSession)
  }

  /// Launches the app from a clean install, then runs the plan's reused flows, as the draft's
  /// preconditions and first steps will.
  private func launch(
    _ plan: Plan, with runner: Runner, relauncher: LifecycleRelauncher, on device: DeviceSession
  ) async throws {
    guard !plan.reusedFlows.isEmpty else {
      try await relauncher.relaunch(clearState: header.launch?.clearState ?? true)
      // A launch returns before the driver sees the app.
      try await device.waitUntilForeground(timeout: .seconds(15))
      return
    }
    let steps = try plan.reusedFlows.enumerated().map { number, ref in
      try Step(
        id: Step.ID(rawValue: "s\(number + 1)"), intent: "Run \(ref)",
        action: .runFlow(try Step.RunFlow(ref)))
    }
    let flow = try Flow(
      id: header.id, name: header.name, intent: header.intent,
      preconditions: Flow.Preconditions(launchApp: header.launch), steps: steps)
    let result = try await runner.run(flow, on: device, variables: variables)
    if let divergence = result.divergence {
      throw CrampetError(
        code: divergence.error.code,
        message: "The reused flows didn't pass: \(divergence.error.message)",
        hint: "Run them with `crampet run`, or plan without them")
    }
  }

  /// Logs what the Operator's `claude` says: the model it started on (D12), its words, and the
  /// trace's new entries after each tool call.
  private static func narrate(
    _ event: ClaudeCodeEvent, model: ClaudeModel, to session: LiveSession, trace: TraceLog
  ) async {
    // Narration: a log that can't be written fails the session at its next state change.
    switch event {
    case .started(let info):
      _ = try? await session.record(
        .agentStarted(role: "operator", model: (info.model ?? model).rawValue))
    case .assistant(let contents):
      for case .text(let text) in contents
      where !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
        _ = try? await session.record(.agentSaid(role: "operator", text: text))
      }
    case .toolResults:
      try? await trace.log()
    case .retrying, .finished, .other:
      break
    }
  }
}

extension ExplorationOutcome {
  init(_ end: DeviceTools.TurnEnd) {
    self =
      switch end {
      case .finished(let summary, let assertions):
        .finished(ExplorationReport(summary: summary, proposedAssertions: assertions))
      case .asked(let question): .asked(question: question)
      }
  }
}

// MARK: - Exploring

/// One session's Operator, on its tools and device.
struct Exploration: Sendable {
  let agent: OperatorAgent
  let tools: DeviceTools
  let budget: ToolBudget
  let trace: TraceLog
  let runner: Runner
  let relauncher: LifecycleRelauncher
  let device: DeviceSession

  /// One Operator turn, with the human's words in the trace first; the trace is logged and
  /// written once the turn has ended.
  func explore(_ turn: ExplorationTurn, in session: SessionID) async throws
    -> ExplorationOutcome
  {
    tools.beginTurn()
    switch turn {
    case .start: break
    case .answer(let text), .feedback(let text): trace.record(user: text)
    }
    let outcome = try await agent.explore(turn, in: session)
    try await trace.save()
    if case .asked = outcome, let limit = budget.exceeded {
      throw CrampetError(
        code: .budgetExceeded,
        message: "The authoring session's budget (\(limit.rawValue)) is spent",
        hint: "Raise agents.operator.budget in crampet.yaml, or author a shorter journey")
    }
    return outcome
  }
}

/// Logs a trace's entries as they're recorded, once each and in order, and writes `trace.json`.
/// The Operator's events log after each tool call; the pipeline saves after each turn. After
/// logging actions it keeps a picture of the screen the last one left in `artifacts/walk~screens/`,
/// for the human's review of the walk, unless the device has moved on since.
///
/// The only way to the recorder, so restarting it always resets `logged` with it.
actor TraceLog {
  private let recorder: TraceRecorder
  let session: LiveSession
  /// A JPEG of the screen the action at the entry left; `nil` when there's none to keep (a later
  /// call moved the device on, a secret is on screen).
  private let screen: @Sendable (_ entry: Int) async -> Data?
  private var logged = 0
  /// Not reset by a restart: a rejected walk's pictures stay with its entries in the log.
  private var screens = 0
  private var isFlushing = false
  private var isWritePending = false

  init(
    recorder: TraceRecorder, session: LiveSession,
    screen: @escaping @Sendable (_ entry: Int) async -> Data? = { _ in nil }
  ) {
    self.recorder = recorder
    self.session = session
    self.screen = screen
  }

  nonisolated var trace: InteractionTrace { recorder.trace }

  nonisolated func record(user text: String) { recorder.record(user: text) }

  /// Logs what's new.
  func log() async throws { try await flush(writing: false) }

  /// Logs what's new and writes `trace.json`, which costs the whole trace: once a turn, not once
  /// a tool call.
  func save() async throws { try await flush(writing: true) }

  /// A flush that comes while one is under way returns at once and leaves its work to that one:
  /// two would log entries twice across the actor's suspensions.
  private func flush(writing: Bool) async throws {
    if writing { isWritePending = true }
    guard !isFlushing else { return }
    isFlushing = true
    defer { isFlushing = false }
    repeat {
      let trace = recorder.trace
      // The screen now is the one the last new action left.
      let lastAction = trace.entries.indices.last { index in
        if index >= logged, case .action = trace.entries[index] { true } else { false }
      }
      while logged < trace.entries.count {
        let index = logged
        // Counted before it's written: a log that can't be written fails the session anyway.
        logged += 1
        if let event = SessionEvent(trace.entries[index]) { try await session.record(event) }
        if index == lastAction { try await keepScreen(after: index) }
      }
      if isWritePending {
        isWritePending = false
        try session.folder.write(trace)
      }
    } while recorder.trace.entries.count > logged || isWritePending
  }

  /// The screen the action at `entry` left, as `walk~screens/<NNN>.jpg`.
  private func keepScreen(after entry: Int) async throws {
    guard let jpeg = await screen(entry) else { return }
    screens += 1
    let path = SessionEvent.walkScreen(screens)
    try session.folder.writeArtifact(jpeg, at: path)
    try await session.record(.artifactCreated(path: path))
  }

  /// Starts the trace over for a new recording; the log keeps the rejected one's entries.
  func restart() {
    recorder.restart()
    logged = 0
  }
}

// MARK: - Synthesizing and verifying

extension AuthoringPipeline {
  /// Which draft each attempt verifies: the Synthesiser pass's first, then, if it failed and the
  /// pass changed it, the deterministic one. The trace doesn't change between attempts, so
  /// there's nothing else to try.
  struct Synthesis {
    private var reviewed = false
    private var failure: CrampetError?

    mutating func failed(_ error: CrampetError) {
      failure = error
    }

    mutating func next(
      after attempts: Int, plan: Plan, report: ExplorationReport, trace: InteractionTrace,
      pipeline: AuthoringPipeline
    ) async throws -> AuthoringSession.Input {
      let draft = try Synthesizer(defaultTimeout: pipeline.project.config.defaults.timeout).draft(
        pipeline.header, plan: plan, trace: trace,
        variables: pipeline.values.filter { plan.vars.contains($0.key) })
      if attempts == 0 {
        let polished = await pipeline.review(draft, plan: plan, report: report)
        reviewed = polished != draft
        return .synthesized(polished)
      }
      if reviewed {
        reviewed = false
        return .synthesized(draft)
      }
      return .fail(
        failure
          ?? CrampetError(code: .internal, message: "The draft failed its verification"))
    }
  }

  /// The Synthesiser pass's version of `draft`; `draft` itself when the pass fails, with a
  /// warning: the deterministic draft is a flow already (docs/06-agents.md §1).
  func review(_ draft: Flow, plan: Plan, report: ExplorationReport) async -> Flow {
    let reviewer = SynthesisReviewerAgent(
      backend: backend, model: model(.synthesizer, AgentRole.synthesizer.defaultModel),
      scratchDirectory: scratch)
    do {
      let reviewed = try await reviewer.review(
        ReviewRequest(draft: draft, plan: plan, report: report)
      ).reviewed
      // What the human reviews the pass's changes against; a log that can't be written fails
      // the session at its next state change.
      _ = try? await session.record(.draftReviewed(deterministic: SessionEvent.FlowText(draft)))
      return reviewed
    } catch {
      _ = try? await session.record(
        .log(
          level: .warning,
          message: """
            The Synthesiser pass failed, so the draft is the deterministic one: \
            \(CrampetError(wrapping: error).message)
            """))
      return draft
    }
  }

  /// Runs `draft` `defaults.verificationRuns` times in a row, each from a clean launch (its
  /// `launchApp`), and logs each run: golden takes them all passing (docs/02-architecture.md,
  /// Determinism). The first failure is the verification's, so the runs after it don't run.
  func verify(_ draft: Flow, attempt: Int, on exploration: Exploration) async throws
    -> AuthoringSession.Input
  {
    let runs = project.config.defaults.verificationRuns
    for run in 1...runs {
      try Task.checkCancellation()
      let result = try await exploration.runner.run(
        draft, on: exploration.device, variables: variables)
      try await session.recordEvidence(of: result)
      try await session.record(
        .draftVerified(
          attempt: attempt, run: run, runs: runs, result: SessionEvent.FlowRecord(result)))
      if let divergence = result.divergence {
        let error = divergence.error
        return .verificationFailed(
          CrampetError(
            code: error.code, message: "Run \(run) of \(runs) failed: \(error.message)",
            hint: error.hint))
      }
    }
    return .verified
  }
}

extension CrampetError {
  /// A state the session reached without what the pipeline set up for it.
  fileprivate static func lost(_ what: String) -> CrampetError {
    CrampetError(code: .internal, message: "The authoring session lost its \(what)")
  }
}
