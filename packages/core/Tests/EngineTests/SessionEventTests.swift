import CrampetDevice
import CrampetPersistence
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetEngine
@testable import CrampetExecution

/// What a run session writes to `events.ndjson`, through Persistence's `EventLog` (D42, D43, D46).
struct SessionEventTests {
  typealias Log = EventLog<SessionEvent>

  static let password = "correct horse battery staple"
  static let start = Date(timeIntervalSinceReferenceDate: 813_661_920)
  static let runID = RunID(rawValue: UUID(uuidString: "6E1C3F4A-2B5D-4C7E-8F90-A1B2C3D4E5F6")!)
  static let setup = Run.Setup(
    platform: .ios, deviceName: "iPhone 17", osName: "iOS", osVersion: OSVersion([27, 0]),
    locale: .standard, build: "b7e1", revision: Run.Revision(commit: "8c0b474", isDirty: true),
    trigger: .cli, environment: "staging", healMode: .off)
  static let failure = CrampetError(
    code: .assertionFailed, message: "`home.greeting` shows `Hi qa`",
    hint: "Check the greeting")

  /// One run of a flow that calls another, as #13 writes it.
  static let run: [SessionEvent] = [
    .stateChanged(state: .queued, error: nil),
    .stateChanged(state: .executing, error: nil),
    .runStarted(
      runID: runID, projectID: "3F2504E0-4F89-41D3-9A0C-0305E82C3301", setup: setup,
      flows: [
        SessionEvent.FlowText(id: "auth.sign-in", text: "crampet: 0\nid: auth.sign-in\n…"),
        SessionEvent.FlowText(id: "home.open", text: "crampet: 0\nid: home.open\n…"),
      ]),
    .runFlowStarted(flowID: "home.open"),
    .runStepStarted(path: StepPath(["s1", "s3"]), flowID: "auth.sign-in", intent: "Sign in"),
    .runStepResult(
      step: SessionEvent.StepRecord(
        path: StepPath(["s1", "s3"]), flowID: "auth.sign-in", status: .passed, durationMs: 812,
        warnings: [
          .selectorDrift(fallback: 1), .noEffect,
          .interruption(
            alert: DeviceAlert(title: "Allow?", message: nil, buttons: ["Allow"]),
            pressed: "Allow"),
        ],
        error: nil)),
    .artifactCreated(path: "home.open/001-s1~s3.snapshot.json"),
    .runStepResult(
      step: SessionEvent.StepRecord(
        path: StepPath(["s2"]), flowID: "home.open", status: .failed, durationMs: 10_004,
        warnings: [], error: failure)),
    .runFlowFinished(
      result: SessionEvent.FlowRecord(
        flowID: "home.open", status: .failed, durationMs: 10_816, stoppedAt: StepPath(["s2"]),
        error: failure, appState: .foreground)),
    .log(level: .info, message: "1 flow failed"),
    .stateChanged(state: .completed, error: nil),
  ]

  @Test func aRunReadsBackAsItWasWritten() async throws {
    let url = try TestProjects.folder().appending(path: "events.ndjson")
    let log = try Log(at: url)
    var written: [Log.Entry] = []
    for (index, event) in Self.run.enumerated() {
      written.append(try await log.append(event, at: Self.start + Double(index)))
    }
    try await log.close()

    #expect(written.map(\.event) == Self.run)
    #expect(try Log.entries(at: url) == written)
    #expect(try Log.entries(at: url, from: 9).map(\.event) == Array(Self.run[8...]))
  }

  @Test func linesAreTheDocumentedFormat() async throws {
    let url = try TestProjects.folder().appending(path: "events.ndjson")
    let log = try Log(at: url)
    for event in Self.run { try await log.append(event, at: Self.start) }
    try await log.close()

    let lines = try String(contentsOf: url, encoding: .utf8).split(separator: "\n")
    let at = #""at":"2026-10-14T09:12:00Z""#
    #expect(lines[1] == #"{"seq":2,\#(at),"event":{"stateChanged":{"state":"executing"}}}"#)
    #expect(
      lines[3] == #"{"seq":4,\#(at),"event":{"runFlowStarted":{"flowID":"home.open"}}}"#)
    #expect(
      lines[7]
        == #"{"seq":8,\#(at),"event":{"runStepResult":{"step":{"durationMs":10004,"error":"#
        + #"{"code":"ASSERTION_FAILED","hint":"Check the greeting","message":"# + #""`home."#
        + #"greeting` shows `Hi qa`"},"flowID":"home.open","path":"s2","status":"failed","#
        + #""warnings":[]}}}}"#)
    #expect(lines[2].contains(#""setup":{"build":"b7e1","deviceName":"iPhone 17","#))
    #expect(lines[2].contains(#""osVersion":"27.0""#))
    #expect(lines[5].contains(#""path":"s1/s3""#))
  }

  @Test func aRunsSelectionReadsBackInTheDocumentedFormat() async throws {
    let url = try TestProjects.folder().appending(path: "events.ndjson")
    let log = try Log(at: url)
    let selected = SessionEvent.runSelected(
      flows: ["home.open"],
      skipped: [
        SessionEvent.SkippedFlow(
          flowID: "billing.pay", restrictedBy: "auth.sign-in", environments: ["staging"])
      ])
    try await log.append(selected, at: Self.start)
    try await log.close()

    #expect(
      try String(contentsOf: url, encoding: .utf8)
        == #"{"seq":1,"at":"2026-10-14T09:12:00Z","event":{"runSelected":{"flows":["home.open"],"#
        + #""skipped":[{"environments":["staging"],"flowID":"billing.pay","#
        + #""restrictedBy":"auth.sign-in"}]}}}"# + "\n")
    #expect(try Log.entries(at: url).map(\.event) == [selected])
  }

  @Test func secretsAreRedactedFromFreeTextOnly() async throws {
    let url = try TestProjects.folder().appending(path: "events.ndjson")
    let log = try Log(at: url, redacting: ["TEST_USER_PASSWORD": Self.password])
    let leaked = CrampetError(
      code: .assertionFailed, message: "Field shows `\(Self.password)`",
      hint: "Not `\(Self.password)`")
    let events: [SessionEvent] = [
      .stateChanged(state: .error, error: leaked),
      .runStepResult(
        step: SessionEvent.StepRecord(
          path: StepPath(["s3"]), flowID: "auth.sign-in", status: .failed, durationMs: 1,
          warnings: [
            .interruption(
              alert: DeviceAlert(
                title: "Save \(Self.password)?", message: Self.password, buttons: ["Not Now"]),
              pressed: "Not Now")
          ],
          error: leaked)),
      .runFlowFinished(
        result: SessionEvent.FlowRecord(
          flowID: "auth.sign-in", status: .failed, durationMs: 1, stoppedAt: StepPath(["s3"]),
          error: leaked, appState: nil)),
      .log(level: .error, message: "typed \(Self.password)"),
    ]
    for event in events { try await log.append(event) }
    try await log.close()

    let text = try String(contentsOf: url, encoding: .utf8)
    #expect(!text.contains(Self.password))
    #expect(text.contains("Field shows `${secrets.TEST_USER_PASSWORD}`"))
    #expect(text.contains("Save ${secrets.TEST_USER_PASSWORD}?"))
    #expect(text.contains("typed ${secrets.TEST_USER_PASSWORD}"))
  }

  @Test func noFlowsEvidenceFolderCanBeTheWalksScreens() {
    #expect(!FlowID(rawValue: SessionEvent.walkScreensFolder).isWellFormed)
    #expect(SessionEvent.walkScreen(12) == "walk~screens/012.jpg")
    // A flow named like the folder's parts keeps its evidence apart.
    #expect(FlowID(rawValue: "walk").evidenceFolder != SessionEvent.walkScreensFolder)
  }

  @Test func idsPathsAndFlowTextsAreNeverRedacted() {
    // A short secret (a PIN) can appear inside an id or a flow's text; redacting there would
    // corrupt the id or change the flow's version (D23).
    let started = Self.run[2]
    let step = Self.run[4]

    #expect(started.redactingSecrets(["PIN": "3F25"]) == started)
    #expect(step.redactingSecrets(["PIN": "s1"]) == step)
  }

  @Test func stepsAndFlowsAreRecordedWithoutTheirEvidence() {
    let step = StepResult(
      path: StepPath(["s1", "s3"]), flowID: "auth.sign-in", status: .failed,
      duration: .milliseconds(812) + .microseconds(999), warnings: [.noEffect], error: Self.failure,
      snapshot: nil, screenshot: Data([0x89, 0x50]))
    let result = RunResult(
      flowID: "home.open", status: .failed, duration: .seconds(10) + .milliseconds(816),
      steps: [step],
      divergence: Divergence(
        path: StepPath(["s1", "s3"]), flowID: "auth.sign-in", intent: "Sign in",
        error: Self.failure, snapshot: nil, screenshot: Data([0x89]), appState: .foreground,
        crash: nil))

    #expect(
      SessionEvent.StepRecord(step)
        == SessionEvent.StepRecord(
          path: StepPath(["s1", "s3"]), flowID: "auth.sign-in", status: .failed, durationMs: 812,
          warnings: [.noEffect], error: Self.failure))
    #expect(
      SessionEvent.FlowRecord(result)
        == SessionEvent.FlowRecord(
          flowID: "home.open", status: .failed, durationMs: 10_816,
          stoppedAt: StepPath(["s1", "s3"]), error: Self.failure, appState: .foreground))
    // Whole milliseconds, rounded down, as the index keeps them (D37).
    #expect(SessionEvent.StepRecord(step).durationMs == step.duration.milliseconds)
  }

  @Test func aPassingFlowStoppedNowhere() {
    let passed = RunResult(
      flowID: "home.open", status: .passed, duration: .milliseconds(5), steps: [],
      divergence: nil)

    let record = SessionEvent.FlowRecord(passed)

    #expect(record.stoppedAt == nil)
    #expect(record.error == nil)
    #expect(record.appState == nil)
  }

  @Test func onlyTerminalStatesEndASession() {
    #expect(
      [
        SessionState.queued, .building, .preparingDevice, .executing, .completed, .error,
        .cancelled,
      ]
      .filter(\.isTerminal) == [.completed, .error, .cancelled])
  }

  // MARK: Authoring

  /// An authoring session's events, each kind once, as the pipeline writes them.
  static let authoring: [SessionEvent] = [
    .authoringStarted(
      projectID: "3F2504E0-4F89-41D3-9A0C-0305E82C3301", intent: "Sign in as \(password)",
      flowID: "authored.sign-in", environment: "staging"),
    .authoringStateChanged(state: .planning, error: nil),
    .planProposed(
      plan: .init(
        intents: ["Type \(password)"], reusedFlows: ["auth.welcome"], vars: ["EMAIL"],
        secrets: ["PASSWORD"], questions: [.init(text: "Which user?", answer: password)])),
    .planRevisionRequested(feedback: "Not \(password)"),
    .agentStarted(role: "operator", model: "claude-sonnet-5-5"),
    .agentSaid(role: "operator", text: "I typed \(password)"),
    .agentSpent(role: "operator", turns: 3, costUSD: 0.02),
    .questionAsked(question: "Delete \(password)?", confirms: ["Delete"]),
    .questionAnswered(answer: "Yes", confirmed: ["Delete"]),
    .traceAction(
      action: .init(
        tool: "fill", target: "#signIn.email", detail: "“\(password)”", outcome: .failed,
        message: "No \(password)")),
    .traceStepMarked(intent: "Sign in"),
    .traceFinished(summary: "Signed in", assertions: ["Home shows"]),
    .explorationFinished(summary: "Signed in", assertions: ["Home shows"]),
    .recordingRejected(feedback: "Again"),
    .recordingApproved,
    .draftReviewed(deterministic: .init(id: "authored.sign-in", text: "crampet: 0\n")),
    .draftSynthesized(attempt: 1, flow: .init(id: "authored.sign-in", text: "crampet: 0\n…")),
    .flowSaved(flowID: "authored.sign-in", path: "authored/sign-in.flow.yaml"),
    .authoringStateChanged(state: .failed, error: failure),
  ]

  @Test func anAuthoringSessionReadsBackAsItWasWrittenWithoutItsSecrets() async throws {
    let url = try TestProjects.folder().appending(path: "events.ndjson")
    let log = try Log(at: url, redacting: ["PASSWORD": Self.password])
    for event in Self.authoring { _ = try await log.append(event) }
    try await log.close()

    let text = try String(contentsOf: url, encoding: .utf8)
    #expect(!text.contains(Self.password))
    let read = try Log.entries(at: url).map(\.event)
    #expect(read == Self.authoring.map { $0.redactingSecrets(["PASSWORD": Self.password]) })
    #expect(read.filter(\.isEnd) == [read.last])
    #expect(text.contains(#"{"recordingApproved":{}}"#))
  }

  @Test func onlyTerminalAuthoringStatesEndASession() {
    #expect(
      SessionEvent.AuthoringState.allCases.filter(\.isTerminal) == [.done, .failed, .cancelled])
    #expect(
      SessionEvent.AuthoringState.allCases.filter(\.awaitsReply) == [
        .awaitingPlanReview, .needsInput, .awaitingReview, .awaitingSave,
      ])
  }
}
