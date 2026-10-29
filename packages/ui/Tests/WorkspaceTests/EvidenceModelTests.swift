import CrampetDevice
import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetWorkspace

/// The Evidence tab's model on a run whose second flow failed where an alert's button was renamed.
@MainActor
struct EvidenceModelTests {
  static let card: FlowID = "pay.delete-card"
  static let signIn: FlowID = "auth.sign-in"
  static let folder = URL(filePath: "/sessions/7CD4", directoryHint: .isDirectory)

  static let paths: [(path: String, bytes: Int)] = [
    ("auth.sign-in/001-s1.snapshot.json", 40_000),
    ("driver.log", 412_000),
    ("pay.delete-card/001-s1~s1.snapshot.json", 41_000),
    ("pay.delete-card/002-s2.snapshot.json", 42_000),
    ("pay.delete-card/divergence.png", 127_000),
    ("pay.delete-card/divergence.snapshot.json", 50_000),
  ]

  static let deleteCardYAML = """
    crampet: 0
    id: pay.delete-card
    name: Delete a single-use card
    intent: Delete the card
    steps:
      - id: s1
        intent: Sign in
        runFlow: { ref: auth.sign-in }
      - id: s2
        intent: Open the card
        tapOn:
          selector: { id: "pay.card" }
      - id: s3
        intent: Confirm deleting the card
        tapOn:
          selector: { role: button, label: "Delete" }

    """

  static let signInYAML = """
    crampet: 0
    id: auth.sign-in
    name: Sign in
    intent: Sign in
    steps:
      - id: s1
        intent: Continue
        tapOn:
          selector: { role: button, label: "Continue" }

    """

  /// - Parameter count: how many of the log's events it has seen; all when `nil`.
  static func run(through count: Int? = nil) throws -> RunViewState {
    let failure = CrampetError(code: .targetNotFound, message: "No button \"Delete\"")
    func step(_ path: String, _ flow: FlowID, _ status: StepResult.Status = .passed)
      -> SessionEvent
    {
      .runStepResult(
        step: SessionEvent.StepRecord(
          path: StepPath(rawValue: path), flowID: flow, status: status, durationMs: 10,
          warnings: [], error: status == .failed ? failure : nil))
    }
    let events: [SessionEvent] = [
      .runStarted(
        runID: RunID(), projectID: "3F2504E0-4F89-41D3-9A0C-0305E82C3301",
        setup: Run.Setup(
          platform: .ios, deviceName: "iPhone 17", osName: "iOS", osVersion: OSVersion([27, 0]),
          locale: .standard, build: nil, revision: nil, trigger: .app, environment: nil,
          healMode: .off),
        flows: [
          SessionEvent.FlowText(id: signIn, text: signInYAML),
          SessionEvent.FlowText(id: card, text: deleteCardYAML),
        ]),
      .artifactCreated(path: "driver.log"),
      .runFlowStarted(flowID: signIn),
      .runStepStarted(path: StepPath(rawValue: "s1"), flowID: signIn, intent: "Continue"),
      step("s1", signIn),
      .runFlowFinished(
        result: SessionEvent.FlowRecord(
          flowID: signIn, status: .passed, durationMs: 100, stoppedAt: nil, error: nil,
          appState: nil)),
      .runFlowStarted(flowID: card),
      .runStepStarted(path: StepPath(rawValue: "s1"), flowID: card, intent: "Sign in"),
      .runStepStarted(path: StepPath(rawValue: "s1/s1"), flowID: signIn, intent: "Continue"),
      step("s1/s1", signIn),
      step("s1", card),
      .runStepStarted(path: StepPath(rawValue: "s2"), flowID: card, intent: "Open the card"),
      step("s2", card),
      .runStepStarted(
        path: StepPath(rawValue: "s3"), flowID: card, intent: "Confirm deleting the card"),
      step("s3", card, .failed),
      .runFlowFinished(
        result: SessionEvent.FlowRecord(
          flowID: card, status: .failed, durationMs: 100, stoppedAt: StepPath(rawValue: "s3"),
          error: failure, appState: nil)),
    ]
    var state = RunViewState()
    for (offset, event) in events.prefix(count ?? events.count).enumerated() {
      state.apply(SessionEntry(seq: offset + 1, at: Date(timeIntervalSince1970: 100), event: event))
    }
    return state
  }

  static func snapshot(_ elements: [ElementNode], system: [ElementNode] = []) -> Snapshot {
    Snapshot(
      generation: 1, appID: "app",
      root: ElementNode(
        ref: ElementRef(0), role: .application, nativeType: "application",
        frame: Rect(x: 0, y: 0, width: 402, height: 874), children: elements),
      system: system, screen: Size(width: 402, height: 874), takenAt: .now)
  }

  static func button(_ number: Int, _ label: String, y: Double = 400) -> ElementNode {
    ElementNode(
      ref: ElementRef(number), role: .button, nativeType: "button", label: label,
      frame: Rect(x: 20, y: y, width: 160, height: 44))
  }

  static let alert = [
    ElementNode(
      ref: ElementRef(10), role: .alert, nativeType: "alert", label: "Delete card?",
      frame: Rect(x: 60, y: 320, width: 280, height: 200),
      children: [button(11, "Cancel", y: 470), button(12, "Delete card", y: 470)])
  ]

  static let green = LastGreenEvidence(
    run: RunID(), session: SessionID(), finishedAt: Date(timeIntervalSince1970: 50),
    snapshot: SessionEvidence.File(
      path: "pay.delete-card/003-s3.snapshot.json", bytes: 50_000,
      url: URL(filePath: "/sessions/green/artifacts/pay.delete-card/003-s3.snapshot.json")))

  static func reader() -> PreviewEvidence {
    PreviewEvidence(
      folder: folder, files: paths,
      snapshots: [
        "pay.delete-card/divergence.snapshot.json": snapshot([], system: alert),
        "pay.delete-card/002-s2.snapshot.json": snapshot([
          ElementNode(
            ref: ElementRef(3), role: .button, nativeType: "button", identifier: "pay.card",
            label: "Card", frame: Rect(x: 20, y: 200, width: 360, height: 120))
        ]),
        // The app's own alert, which a tap finds, unlike a system one.
        "pay.delete-card/003-s3.snapshot.json": snapshot(
          [
            ElementNode(
              ref: ElementRef(10), role: .alert, nativeType: "alert", label: "Delete card?",
              frame: Rect(x: 60, y: 320, width: 280, height: 200),
              children: [button(11, "Cancel", y: 470), button(12, "Delete", y: 470)])
          ]),
      ],
      lastGreen: green)
  }

  func loaded() async throws -> (EvidenceModel, RunViewState) {
    let run = try Self.run()
    let model = EvidenceModel(session: SessionID(), reader: Self.reader())
    await model.load(in: run)
    return (model, run)
  }

  @Test func groupsTheSessionsFilesFirstThenEachFlowsInRunOrder() async throws {
    let (model, run) = try await loaded()

    let groups = model.groups(in: run)

    #expect(groups.map(\.id) == ["", "auth.sign-in", "pay.delete-card"])
    #expect(groups.map(\.status) == [nil, .passed, .failed])
    #expect(groups[0].items.map(\.kind) == [.log])
    #expect(groups[2].items.map(\.step?.rawValue) == ["s1/s1", "s2", "s3", "s3"])
    #expect(groups[2].items.map(\.isDivergence) == [false, false, true, true])
    #expect(groups[2].bytes == 260_000)
    #expect(model.count == 6)
    #expect(model.count(of: .snapshot) == 4)
  }

  @Test func foldsPassedFlowsUntilTheyreUnfolded() async throws {
    let (model, run) = try await loaded()
    let groups = model.groups(in: run)

    #expect(groups.map(model.isFolded) == [false, true, false])
    model.toggle(groups[1])
    model.toggle(groups[2])
    #expect(groups.map(model.isFolded) == [false, false, true])
  }

  @Test func filtersByKindAndSearchesFlowsStepsAndIntents() async throws {
    let (model, run) = try await loaded()

    model.kind = .screenshot
    #expect(model.groups(in: run).flatMap(\.items).map(\.name) == ["divergence.png"])
    model.kind = nil
    model.query = "open the CARD"
    #expect(
      model.groups(in: run).flatMap(\.items).map(\.path) == ["pay.delete-card/002-s2.snapshot.json"]
    )
    // A flow's name; the step a called flow's file shows is the called one's.
    model.query = "Sign in"
    #expect(model.groups(in: run).map(\.id) == ["auth.sign-in"])
  }

  @Test func startsOnWhereTheFailedFlowStoppedWithItsNearestElementsAndLastGreen() async throws {
    let (model, _) = try await loaded()

    #expect(model.selection == "pay.delete-card/divergence.png")
    let stop = try #require(model.stops.first)
    #expect(model.stops.count == 1)
    #expect(stop.flowID == Self.card)
    #expect(stop.step == StepPath(rawValue: "s3"))
    #expect(stop.error?.code == .targetNotFound)
    #expect(stop.definition?.selector == #"{ role: button, label: "Delete" }"#)
    #expect(stop.screenshot?.name == "divergence.png")
    #expect(stop.nearest.map(\.title) == [#"button "Delete card""#, #"alert "Delete card?""#])
    #expect(stop.lastGreen == Self.green)
  }

  @Test func previewsAStepsSnapshotWithTheElementItMatched() async throws {
    let (model, run) = try await loaded()
    model.selection = "pay.delete-card/002-s2.snapshot.json"

    await model.loadPreview(in: run)

    guard case .snapshot(let preview) = model.preview else {
      Issue.record("Expected a snapshot, got \(String(describing: model.preview))")
      return
    }
    #expect(preview.elements.map(\.title) == [#"button "Card""#])
    #expect(preview.elements.map(\.mark) == [.matched])
  }

  @Test func previewsWhereItStoppedWithTheNearestElementsMarked() async throws {
    let (model, run) = try await loaded()
    model.selection = "pay.delete-card/divergence.snapshot.json"

    await model.loadPreview(in: run)

    guard case .snapshot(let preview) = model.preview else {
      Issue.record("Expected a snapshot")
      return
    }
    #expect(preview.elements.filter { $0.mark == .nearest }.map(\.id) == ["e10", "e12"])
    #expect(preview.elements.allSatisfy { $0.isSystem })
  }

  @Test func aKeyboardsKeysAreMarkedAsKeys() {
    let keyboard = ElementNode(
      ref: ElementRef(20), role: .keyboard, nativeType: "keyboard",
      frame: Rect(x: 0, y: 600, width: 402, height: 274),
      children: [Self.button(21, "7", y: 620)])

    let preview = SnapshotPreview(
      Self.snapshot([Self.button(1, "Pay")], system: [keyboard]), step: nil)

    #expect(preview.elements.map(\.isKey) == [false, false, true])
    #expect(preview.elements.map(\.title) == [#"button "Pay""#, "keyboard", #"button "7""#])
  }

  @Test func aFileThatDoesntReadSaysWhy() async throws {
    let (model, run) = try await loaded()
    model.selection = "auth.sign-in/001-s1.snapshot.json"

    await model.loadPreview(in: run)

    guard case .failed(let message) = model.preview else {
      Issue.record("Expected a failure")
      return
    }
    #expect(message.contains("auth.sign-in/001-s1"))
  }

  @Test func comparesWhereItStoppedWithTheLastGreenRun() async throws {
    let (model, run) = try await loaded()

    await model.compare(try #require(model.stops.first), in: run)

    let comparison = try #require(model.comparison)
    #expect(comparison.green.elements.first { $0.mark == .matched }?.title == #"button "Delete""#)
    #expect(comparison.changes.removed.map(\.title) == [#"button "Delete""#])
    #expect(comparison.changes.added.map(\.title) == [#"button "Delete card""#])
  }

  @Test func movesToAFlowThatFailsWhileTheTabIsOpen() async throws {
    // Up to the second flow's start: the first passed, so nothing has stopped.
    let running = try Self.run(through: 7)
    let model = EvidenceModel(session: SessionID(), reader: Self.reader())
    await model.load(in: running)
    #expect(model.stops.isEmpty)
    model.selection = "driver.log"

    await model.load(in: try Self.run())

    #expect(model.selection == "pay.delete-card/divergence.png")
    // Already on where a flow stopped, a reader stays there.
    model.selection = "pay.delete-card/divergence.snapshot.json"
    await model.load(in: try Self.run())
    #expect(model.selection == "pay.delete-card/divergence.snapshot.json")
  }

  @Test func whereARetriedFlowStoppedIsItsLastAttempts() async throws {
    let reader = PreviewEvidence(
      folder: Self.folder,
      files: Self.paths + [
        ("pay.delete-card@2/divergence.png", 1), ("notes/readme.txt", 1),
      ],
      snapshots: [
        "pay.delete-card/divergence.snapshot.json": Self.snapshot([], system: Self.alert)
      ])
    let run = try Self.run()
    let model = EvidenceModel(session: SessionID(), reader: reader)

    await model.load(in: run)

    let stop = try #require(model.stops.first)
    #expect(stop.screenshot?.path == "pay.delete-card@2/divergence.png")
    // The first attempt's snapshot isn't where the result stopped.
    #expect(stop.snapshot == nil)
    #expect(!stop.canCompare)
    let first = model.items.first { $0.path == "pay.delete-card/divergence.png" }
    #expect(first?.step == nil)
    #expect(model.items.first { $0.path == "notes/readme.txt" }?.folder == "")
  }

  @Test func aGreenSnapshotThatDoesntReadSaysWhyItCantCompare() async throws {
    let missing = LastGreenEvidence(
      run: RunID(), session: SessionID(), finishedAt: .now,
      snapshot: SessionEvidence.File(
        path: "pay.delete-card/003-s3.snapshot.json", bytes: 1,
        url: URL(filePath: "/sessions/gone/artifacts/pay.delete-card/009-s9.snapshot.json")))
    let reader = PreviewEvidence(
      folder: Self.folder, files: Self.paths,
      snapshots: [
        "pay.delete-card/divergence.snapshot.json": Self.snapshot([], system: Self.alert)
      ], lastGreen: missing)
    let run = try Self.run()
    let model = EvidenceModel(session: SessionID(), reader: reader)
    await model.load(in: run)
    model.selection = "pay.delete-card/divergence.png"
    let shown = model.preview

    await model.compare(try #require(model.stops.first), in: run)

    #expect(model.comparison == nil)
    #expect(model.comparisonFailure?.isEmpty == false)
    #expect(model.preview == shown)
  }

  @Test func movesTheSelectionThroughTheUnfoldedFiles() async throws {
    let (model, run) = try await loaded()
    model.selection = "driver.log"

    model.moveSelection(by: 1, in: run)
    #expect(model.selection == "pay.delete-card/001-s1~s1.snapshot.json")
    model.moveSelection(by: -5, in: run)
    #expect(model.selection == "driver.log")
  }

  @Test func readsALogFromItsEnd() async throws {
    let url = FileManager.default.temporaryDirectory.appending(path: "\(UUID()).log")
    defer { try? FileManager.default.removeItem(at: url) }
    try Data((1...2_000).map { "line \($0)" }.joined(separator: "\n").appending("\n").utf8)
      .write(to: url)

    let lines = try await EvidenceModel.tail(of: url, lines: 3)

    #expect(lines == ["line 1998", "line 1999", "line 2000"])
    #expect(try await EvidenceModel.tail(of: url, lines: 5_000).first == "line 1")
  }
}
