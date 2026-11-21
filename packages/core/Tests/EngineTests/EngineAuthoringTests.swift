import CrampetDevice
import CrampetDeviceTestSupport
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation
import MCP
import Synchronization
import Testing

@testable import CrampetEngine

/// Authoring sessions on a fake platform with scripted agents: every state from the intent to the
/// saved flow, driven through `reply` as `crampet author` drives it, and what the log, `trace.json`
/// and the project's flows hold afterwards.
struct EngineAuthoringTests {
  // MARK: A whole session

  @Test(.timeLimit(.minutes(1)))
  func aSessionGoesFromTheIntentToASavedFlow() async throws {
    let agents = ScriptedAgents(
      plans: [Self.plan(intent: "Continue past the welcome"), Self.plan(intent: "Tap Continue")],
      operatorTurns: [Self.askToContinue, Self.continueAndFinish])
    let (engine, platform, project) = try await Self.setUp(agents: agents)

    let handle = try await engine.startAuthoring(
      project,
      AuthoringRequest(
        intent: "Continue past the welcome", environment: "staging", device: FakeLifecycle.id,
        launchArguments: ["-skipLogin"]))
    #expect(handle.flowID == "authored.continue-past-the-welcome")
    var log = Follower(await engine.events(handle.session))

    // The plan: sent back once, then answered and approved.
    let proposed = try await log.until(.awaitingPlanReview)
    #expect(proposed.events.contains { if case .planProposed = $0 { true } else { false } })
    await #expect(throws: CrampetError.self) {
      try await engine.reply(handle.session, .approvePlan)
    }
    try await engine.reply(handle.session, .revisePlan(feedback: "Say what the step taps"))
    let revised = try await log.until(.awaitingPlanReview)
    let plan = try #require(revised.plans.last)
    #expect(plan.intents == ["Tap Continue"])
    try await engine.reply(
      handle.session, .editPlan(plan.answering(["Which account?": "The default one"])))
    try await engine.reply(handle.session, .approvePlan)

    // The Operator is refused the dangerous tap and asks; the answer allows it once.
    let asked = try await log.until(.needsInput)
    #expect(
      asked.events.contains(
        .questionAsked(question: "May I tap Continue?", confirms: ["Continue"])))
    #expect(asked.events.contains(.agentStarted(role: "operator", model: "claude-sonnet-5-5")))
    try await engine.reply(handle.session, .answer("Yes, go ahead", confirming: true))

    let recorded = try await log.until(.awaitingReview)
    #expect(
      recorded.events.contains(
        .explorationFinished(summary: "Home greets the user", assertions: ["The greeting shows"])))
    #expect(recorded.events.contains(.traceStepMarked(intent: "Tap Continue")))
    try await engine.reply(handle.session, .approveRecording)

    // The Synthesiser pass's answer isn't a patch: the deterministic draft is verified and saved.
    let verified = try await log.until(.awaitingSave)
    let draft = try #require(
      verified.events.compactMap { event in
        if case .draftSynthesized(_, let flow) = event { flow } else { nil }
      }.last)
    #expect(draft.id == handle.flowID)
    #expect(draft.text.contains("ref: app.home"))
    #expect(draft.text.contains(#"id: "home.continue""#) || draft.text.contains("home.continue"))
    let warnings = verified.events.compactMap { event in
      if case .log(.warning, let message) = event { message } else { nil }
    }
    #expect(warnings.contains { $0.contains("Synthesiser pass") })
    // Golden takes `defaults.verificationRuns` (3) clean runs in a row.
    let runs = verified.events.compactMap { event in
      if case .draftVerified(let attempt, let run, let runs, let result) = event {
        "\(attempt) \(run)/\(runs) \(result.status.rawValue)"
      } else {
        nil
      }
    }
    #expect(runs == ["1 1/3 passed", "1 2/3 passed", "1 3/3 passed"])

    try await engine.reply(handle.session, .save)
    let done = try await log.toEnd()
    #expect(done.events.last == .authoringStateChanged(state: .done, error: nil))
    let saved = try #require(
      done.events.compactMap { event in
        if case .flowSaved(let id, let path) = event { (id, path) } else { nil }
      }.first)
    #expect(saved.0 == handle.flowID)
    let file = project.root.appending(path: ".crampet/flows").appending(path: saved.1)
    #expect(try String(contentsOf: file, encoding: .utf8) == draft.text)

    // The whole log, in order, by kind.
    let reads = [proposed, revised, asked, recorded, verified, done]
    let kinds = reads.flatMap(\.entries).map(\.event.kind)
    #expect(
      kinds == [
        "authoringStarted", "state planning", "planProposed", "state awaitingPlanReview",
        "planRevisionRequested", "state planning", "planProposed", "state awaitingPlanReview",
        "planEdited", "planApproved", "state preparing", "artifactCreated", "state exploring",
        "agentStarted", "agentSaid", "agentSpent", "traceAction", "questionAsked",
        "state needsInput", "questionAnswered", "state exploring", "agentStarted", "agentSaid",
        "agentSpent", "traceAction", "traceStepMarked", "traceFinished", "explorationFinished",
        "state awaitingReview", "recordingApproved", "state synthesizing", "log",
        "draftSynthesized", "state verifying",
      ]
        + Array(
          repeating: ["artifactCreated", "artifactCreated", "artifactCreated", "draftVerified"],
          count: 3
        ).flatMap(\.self) + [
          "state awaitingSave", "flowSaved", "state done",
        ])

    // The trace, in the session's folder: the refused tap, the one that went through, the step.
    let trace = try SessionFolder(url: handle.folder.url).readTrace()
    let tools = trace.entries.compactMap { entry in
      if case .action(let action) = entry { action.kind.tool } else { nil }
    }
    #expect(tools == ["tap", "tap"])
    #expect(trace.entries.contains { if case .user = $0 { true } else { false } })

    // The agents: the Planner twice, the second time with the plan sent back; the Operator on
    // one conversation, resumed.
    #expect(agents.turns(of: "planner").count == 2)
    #expect(agents.turns(of: "planner").last?.prompt.contains("Say what the step taps") == true)
    let operatorTurns = agents.turns(of: "operator")
    #expect(operatorTurns.count == 2)
    let resumes = if case .resume = operatorTurns.last?.conversation { true } else { false }
    #expect(resumes, "The Operator's second turn should resume its conversation")
    #expect(operatorTurns.first?.prompt.contains("qa@example.com") == true)
    #expect(platform.log.last == "stopDriver")
    await #expect(throws: CrampetError.self) { try await engine.reply(handle.session, .save) }
  }

  // MARK: Rejecting a recording

  @Test(.timeLimit(.minutes(1)))
  func aRejectedRecordingStartsOverFromACleanLaunch() async throws {
    let plan = """
      {"intents":["Tap Continue"],"reusedFlows":["app.home"],"vars":[],"secrets":[],\
      "openQuestions":[]}
      """
    // Refused on Continue, the agent taps the greeting instead and finishes. Rejected, it asks
    // something unrelated, then asks to tap Continue and does once allowed.
    let wrongWalk: ScriptedAgents.OperatorTurn = { client in
      try await client.call("observe")
      try await client.call("tap", ["ref": "e3"])
      try await client.call("tap", ["ref": "e2"])
      try await client.call("mark_step", ["intent": "Tap Continue"])
      try await client.call("finish", ["summary": "Tapped the greeting"])
    }
    let askWhich: ScriptedAgents.OperatorTurn = { client in
      try await client.call("observe")
      try await client.call("ask_user", ["question": "Which button is Continue?"])
    }
    let agents = ScriptedAgents(
      plans: [plan],
      operatorTurns: [wrongWalk, askWhich, Self.askToContinue, Self.continueAndFinish])
    let (engine, platform, project) = try await Self.setUp(agents: agents)
    let handle = try await engine.startAuthoring(
      project,
      AuthoringRequest(intent: "Tap Continue", environment: "staging", device: FakeLifecycle.id))
    var log = Follower(await engine.events(handle.session))
    _ = try await log.until(.awaitingPlanReview)
    try await engine.reply(handle.session, .approvePlan)
    _ = try await log.until(.awaitingReview)
    let launches = platform.log.filter { $0.hasPrefix("install") }.count
    try await engine.reply(handle.session, .rejectRecording(feedback: "Tap Continue, not the text"))

    // Relaunched, and the first walk's refusal isn't this question's to confirm.
    let asked = try await log.until(.needsInput)
    #expect(
      asked.events.contains(.questionAsked(question: "Which button is Continue?", confirms: [])))
    #expect(platform.log.filter { $0.hasPrefix("install") }.count == launches + 1)
    await #expect(throws: CrampetError.self) {
      try await engine.reply(handle.session, .answer("The second", confirming: true))
    }
    try await engine.reply(handle.session, .answer("The second"))
    let allowed = try await log.until(.needsInput)
    #expect(
      allowed.events.contains(
        .questionAsked(question: "May I tap Continue?", confirms: ["Continue"])))
    try await engine.reply(handle.session, .answer("Yes", confirming: true))
    _ = try await log.until(.awaitingReview)
    try await engine.reply(handle.session, .approveRecording)
    _ = try await log.until(.awaitingSave)

    // `trace.json`, which the draft was written from, is the new walk's: the refused tap on
    // Continue and the allowed one, not the greeting the rejected walk tapped.
    let trace = try SessionFolder(url: handle.folder.url).readTrace()
    let actions = trace.entries.compactMap { entry in
      if case .action(let action) = entry { action } else { nil }
    }
    #expect(actions.map(\.kind.tool) == ["tap", "tap"])
    #expect(actions.allSatisfy { $0.target?.fingerprint.identifier == "home.continue" })
    #expect(agents.turns(of: "operator")[1].prompt.contains("launched again"))
    await engine.cancel(handle.session)
  }

  // MARK: Verifying

  @Test(.timeLimit(.minutes(1)))
  func theDraftRunsAsManyTimesAsTheProjectSays() async throws {
    let (engine, _, project) = try await Self.setUp(
      agents: Self.walkToContinue(), config: "defaults: { verificationRuns: 2 }")
    let verified = try await Self.authorToVerification(engine, project, until: .awaitingSave)
    #expect(verified.runs == ["1 1/2 passed", "1 2/2 passed"])
    await engine.cancel(verified.session)
  }

  @Test(.timeLimit(.minutes(1)))
  func theDraftsCoverageWarningsFollowIt() async throws {
    // Continue isn't dangerous here, and the Operator proposes no check after tapping it (O9).
    let (engine, _, project) = try await Self.setUp(
      agents: Self.walkToContinue(), config: "defaults: { verificationRuns: 1 }")
    let verified = try await Self.authorToVerification(engine, project, until: .awaitingSave)
    let kinds = verified.read.events.map(\.kind)
    let synthesized = try #require(kinds.firstIndex(of: "draftSynthesized"))
    let draft = try #require(
      verified.read.events.compactMap { event in
        if case .draftSynthesized(_, let flow) = event { flow } else { nil }
      }.last)
    let last = try #require(try Flow(yaml: draft.text).steps.last?.id)
    #expect(
      verified.read.events[synthesized + 1]
        == .log(
          level: .warning,
          message: """
            The draft: Nothing is asserted after `\(last)`, the last action: the flow passes \
            whatever it did
            """))
    await engine.cancel(verified.session)
  }

  @Test(.timeLimit(.minutes(1)))
  func aFailedRunEndsTheVerificationAndReportsBack() async throws {
    // The Operator's tap is the first; each run taps once, so the third tap is run 2's.
    let driver = ForegroundDriver(ScriptedDriver(screens: [Self.screen]))
    let ui = FailingDriver(driver, failing: 3)
    let (engine, _, project) = try await Self.setUp(
      agents: Self.walkToContinue(), config: "defaults: { verificationRuns: 3 }", ui: ui)
    let ended = try await Self.authorToVerification(engine, project, until: .failed)

    // Run 3 never runs; with no other draft to try, the session fails with run 2's error.
    #expect(ended.runs == ["1 1/3 passed", "1 2/3 error"])
    guard case .authoringStateChanged(.failed, let error?) = ended.read.events.last else {
      Issue.record("Expected a failure, got \(String(describing: ended.read.events.last))")
      return
    }
    #expect(error.code == .xctestException)
    #expect(error.message == "Run 2 of 3 failed: The tap threw")
  }

  // MARK: What the human reviews

  @Test(.timeLimit(.minutes(1)))
  func theScreensTheActionsLeftAndThePassesChangesAreLogged() async throws {
    let agents = ScriptedAgents(
      plans: [Self.plan(intent: "Tap Continue")], reviews: [Self.review],
      operatorTurns: [Self.tapAndFinish])
    let ui = FramingDriver(ForegroundDriver(ScriptedDriver(screens: [Self.screen])))
    let (engine, _, project) = try await Self.setUp(
      agents: agents, config: "defaults: { verificationRuns: 1 }", ui: ui)
    let verified = try await Self.authorToVerification(engine, project, until: .awaitingSave)
    #expect(verified.runs == ["1 1/1 passed"])
    await engine.cancel(verified.session)
    var events: [SessionEvent] = []
    for try await entry in await engine.events(verified.session) { events.append(entry.event) }

    // The screen after the tap, right after it, in the session's artifacts.
    let tap = try #require(events.firstIndex { if case .traceAction = $0 { true } else { false } })
    #expect(events[tap + 1] == .artifactCreated(path: "walk~screens/001.jpg"))
    let screen = try #require(
      try await engine.evidence(of: verified.session).files.first {
        $0.path == "walk~screens/001.jpg"
      })
    #expect(try Data(contentsOf: screen.url) == FramingDriver.jpeg)

    // The deterministic draft, then the pass's version of it, which verifies.
    let reviewed = try #require(
      events.firstIndex { if case .draftReviewed = $0 { true } else { false } })
    guard case .draftReviewed(let deterministic) = events[reviewed],
      case .draftSynthesized(1, let polished) = events[reviewed + 1]
    else {
      Issue.record("No review before the draft: \(events)")
      return
    }
    #expect(deterministic.text.contains("intent: Tap Continue"))
    #expect(!deterministic.text.contains("a1"))
    #expect(polished.text.contains("intent: Continue past the welcome"))
    #expect(polished.text.contains("id: a1"))
  }

  /// Renames the tap and adds a check that the greeting shows.
  static let review = """
    {"operations":[\
    {"op":"replace","path":"/steps/{id=s2}/intent","value":"Continue past the welcome"},\
    {"op":"add","path":"/steps/-","value":{"id":"a1","intent":"The greeting shows",\
    "assertVisible":{"selector":{"id":"home.greeting"}}}}]}
    """

  /// One Operator turn that taps Continue and finishes, for a project where Continue isn't
  /// dangerous.
  static func walkToContinue() -> ScriptedAgents {
    ScriptedAgents(plans: [Self.plan(intent: "Tap Continue")], operatorTurns: [Self.tapAndFinish])
  }

  static let tapAndFinish: ScriptedAgents.OperatorTurn = { client in
    try await client.call("observe")
    try await client.call("tap", ["ref": "e3"])
    try await client.call("mark_step", ["intent": "Tap Continue"])
    try await client.call("finish", ["summary": "Tapped Continue"])
  }

  /// Approves the plan and the recording, and reads the log up to `state`, with each
  /// verification run as `<attempt> <run>/<runs> <status>`.
  private static func authorToVerification(
    _ engine: Engine, _ project: Project, until state: SessionEvent.AuthoringState
  ) async throws -> (session: SessionID, read: Follower.Read, runs: [String]) {
    let handle = try await engine.startAuthoring(
      project,
      AuthoringRequest(intent: "Tap Continue", environment: "staging", device: FakeLifecycle.id))
    var log = Follower(await engine.events(handle.session))
    let review = try await log.until(.awaitingPlanReview)
    let plan = try #require(review.plans.last)
    try await engine.reply(
      handle.session, .editPlan(plan.answering(["Which account?": "The default one"])))
    try await engine.reply(handle.session, .approvePlan)
    _ = try await log.until(.awaitingReview)
    try await engine.reply(handle.session, .approveRecording)
    let read = try await log.until(state)
    let runs = read.events.compactMap { event in
      if case .draftVerified(let attempt, let run, let runs, let result) = event {
        "\(attempt) \(run)/\(runs) \(result.status.rawValue)"
      } else {
        nil
      }
    }
    return (handle.session, read, runs)
  }

  // MARK: Cancelling and refusals

  @Test(.timeLimit(.minutes(1)))
  func cancellingWhileItWaitsEndsItCancelled() async throws {
    let agents = ScriptedAgents(plans: [Self.plan(intent: "Tap Continue")], operatorTurns: [])
    let (engine, platform, project) = try await Self.setUp(agents: agents)
    let handle = try await engine.startAuthoring(
      project,
      AuthoringRequest(intent: "Tap Continue", environment: "staging", device: FakeLifecycle.id))
    var log = Follower(await engine.events(handle.session))
    _ = try await log.until(.awaitingPlanReview)

    await engine.cancel(handle.session)
    let ended = try await log.toEnd()
    #expect(ended.events.last == .authoringStateChanged(state: .cancelled, error: nil))
    // Nothing was prepared, so there's no driver to stop.
    #expect(platform.log.isEmpty)
    await #expect(throws: CrampetError.self) {
      try await engine.reply(handle.session, .approvePlan)
    }
    // An ended session replays from its folder.
    let replayed = try await EngineRunTests.collect(engine.events(handle.session))
    #expect(replayed.last?.event == ended.events.last)
  }

  @Test(.timeLimit(.minutes(1)))
  func aPlannerThatFailsFailsTheSession() async throws {
    let agents = ScriptedAgents(plans: [#"{"intents":[]}"#], operatorTurns: [])
    let (engine, _, project) = try await Self.setUp(agents: agents)
    let handle = try await engine.startAuthoring(
      project, AuthoringRequest(intent: "Tap Continue", device: FakeLifecycle.id))
    let entries = try await EngineRunTests.collect(engine.events(handle.session))
    guard case .authoringStateChanged(.failed, let error?) = entries.last?.event else {
      Issue.record("Expected a failure, got \(String(describing: entries.last?.event))")
      return
    }
    #expect(error.code == .agentOutputInvalid)
  }

  @Test func whatItCantStartWithIsRefusedUpFront() async throws {
    let agents = ScriptedAgents(plans: [], operatorTurns: [])
    let (engine, _, project) = try await Self.setUp(agents: agents)
    for request in [
      AuthoringRequest(intent: "  ", device: FakeLifecycle.id),
      AuthoringRequest(intent: "Tap", environment: "prod", device: FakeLifecycle.id),
      AuthoringRequest(intent: "Tap", device: FakeLifecycle.id, flowID: "app.home"),
      AuthoringRequest(intent: "Tap", device: FakeLifecycle.id, flowID: "not an id"),
    ] {
      let error = await #expect(throws: CrampetError.self) {
        try await engine.startAuthoring(project, request)
      }
      #expect(error?.code == .invalidArguments, "\(request)")
    }
  }

  // MARK: - The script

  /// The Planner's answer: one step, after `app.home`, with one question.
  static func plan(intent: String) -> String {
    """
    {"intents":["\(intent)"],"reusedFlows":["app.home"],"vars":["TEST_USER_EMAIL"],\
    "secrets":[],"openQuestions":["Which account?"]}
    """
  }

  /// The welcome screen: e2 the greeting, e3 Continue, the same after every tap.
  static let screen: [ScriptedDriver.Element] = [
    .init(.staticText, "StaticText", identifier: "home.greeting", label: "Welcome"),
    .init(.button, "Button", identifier: "home.continue", label: "Continue"),
  ]

  static let askToContinue: ScriptedAgents.OperatorTurn = { client in
    try await client.call("observe")
    let refused = try await client.call("tap", ["ref": "e3"])
    #expect(refused.contains("CONFIRMATION_REQUIRED"))
    try await client.call("ask_user", ["question": "May I tap Continue?"])
  }

  static let continueAndFinish: ScriptedAgents.OperatorTurn = { client in
    let tapped = try await client.call("tap", ["ref": "e3"])
    #expect(tapped.hasPrefix("Tapped e3."))
    try await client.call("mark_step", ["intent": "Tap Continue"])
    try await client.call(
      "finish",
      [
        "summary": "Home greets the user",
        "assertions": [
          ["intent": "The greeting shows", "ref": "e2", "check": "text", "text": "Welcome"]
        ],
      ])
  }

  /// A project on the welcome screen, its last line of `crampet.yaml` `config`.
  static func setUp(
    agents: ScriptedAgents, config: String = "dangerousLabels: [Continue]",
    ui: (any UIDriver)? = nil
  ) async throws -> (Engine, FakePlatform, Project) {
    let platform = FakePlatform(ui: ui ?? ForegroundDriver(ScriptedDriver(screens: [screen])))
    let engine = try TestProjects.engine(adapters: platform.adapters(agents: agents))
    let root = try TestProjects.folder()
    let directory = root.appending(path: ".crampet")
    try FileManager.default.createDirectory(
      at: directory.appending(path: "env"), withIntermediateDirectories: true)
    try FileManager.default.createDirectory(
      at: directory.appending(path: "flows/app"), withIntermediateDirectories: true)
    try Data(
      """
      crampet: 0
      project:
        id: \(TestProjects.id)
      targets:
        ios: { project: App.xcodeproj, scheme: App, bundleId: com.example.app }
      environments:
        staging: { vars: [TEST_USER_EMAIL], secrets: [PIN] }
      \(config)

      """.utf8
    ).write(to: directory.appending(path: "crampet.yaml"))
    try Data("TEST_USER_EMAIL=qa@example.com\nSECRET_PIN=482915\n".utf8)
      .write(to: directory.appending(path: "env/staging.env"))
    try Data(
      """
      crampet: 0
      id: app.home
      name: Home
      intent: The app opens on its welcome
      steps:
        - id: s1
          intent: The greeting shows
          assertVisible:
            selector: { id: "home.greeting" }

      """.utf8
    ).write(to: directory.appending(path: "flows/app/home.flow.yaml"))
    return (engine, platform, try await engine.openProject(at: root))
  }
}

/// A driver whose `failing`-th action throws, as a tap the driver can't do would.
private final class FailingDriver: ScreenOnlyDriver {
  private let driver: ForegroundDriver
  private let failing: Int
  private let acted = Mutex(0)

  init(_ driver: ForegroundDriver, failing: Int) {
    self.driver = driver
    self.failing = failing
  }

  func appState(of appID: String) async throws -> AppState { .foreground }

  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot
  {
    try await driver.snapshot(
      of: appID, generation: generation, includingSystemSurfaces: includingSystemSurfaces)
  }

  func act(
    _ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration
  ) async throws -> ActionOutcome {
    let count = acted.withLock {
      $0 += 1
      return $0
    }
    if count == failing { throw CrampetError(code: .xctestException, message: "The tap threw") }
    return try await driver.act(action, on: target, in: appID, timeout: timeout)
  }

  func hideKeyboard(in appID: String) async throws {}
}

/// A driver that also takes pictures of the screen, all the same.
private final class FramingDriver: ScreenOnlyDriver {
  static let jpeg = Data([0xFF, 0xD8, 0xFF, 0xD9])
  private let driver: ForegroundDriver

  init(_ driver: ForegroundDriver) {
    self.driver = driver
  }

  func appState(of appID: String) async throws -> AppState { .foreground }

  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot
  {
    try await driver.snapshot(
      of: appID, generation: generation, includingSystemSurfaces: includingSystemSurfaces)
  }

  func act(
    _ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration
  ) async throws -> ActionOutcome {
    try await driver.act(action, on: target, in: appID, timeout: timeout)
  }

  func hideKeyboard(in appID: String) async throws {}

  func screenFrame(scale: Double) async throws -> DeviceFrame {
    DeviceFrame(jpeg: Self.jpeg, size: Size(width: 1, height: 2), capturedAt: .now)
  }
}

/// Reads one session's stream a state at a time.
private struct Follower {
  struct Read {
    let entries: [SessionEntry]
    var events: [SessionEvent] { entries.map(\.event) }
    var plans: [SessionEvent.PlanRecord] {
      events.compactMap { event in
        switch event {
        case .planProposed(let plan), .planEdited(let plan): plan
        default: nil
        }
      }
    }
  }

  private var iterator: AsyncThrowingStream<SessionEntry, any Error>.Iterator

  init(_ stream: AsyncThrowingStream<SessionEntry, any Error>) {
    iterator = stream.makeAsyncIterator()
  }

  /// The entries up to the one that moves the session to `state`, that one included.
  mutating func until(_ state: SessionEvent.AuthoringState) async throws -> Read {
    var entries: [SessionEntry] = []
    while let entry = try await iterator.next() {
      entries.append(entry)
      if case .authoringStateChanged(let reached, let error) = entry.event {
        if reached == state { return Read(entries: entries) }
        if reached.isTerminal {
          Issue.record("Ended \(reached) before \(state): \(String(describing: error))")
          return Read(entries: entries)
        }
      }
    }
    Issue.record("The stream ended before \(state)")
    return Read(entries: entries)
  }

  mutating func toEnd() async throws -> Read {
    var entries: [SessionEntry] = []
    while let entry = try await iterator.next() { entries.append(entry) }
    return Read(entries: entries)
  }
}

extension SessionEvent {
  /// Its case's name, and an authoring state change's state.
  fileprivate var kind: String {
    if case .authoringStateChanged(let state, _) = self { return "state \(state.rawValue)" }
    return String(String(describing: self).prefix { $0 != "(" })
  }
}
