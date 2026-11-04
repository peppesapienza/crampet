import CrampetDesignSystem
import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import CrampetWorkspace
import Foundation
import Testing

@testable import CrampetFeatures

/// The prototype renders the recorded sessions as the app projects them (ADR-0018): this replays
/// each one through the Workspace reducer and the screens' own wording, and checks the result
/// against `Fixtures/sessions/projected.json`, which apps/prototype reads. Run it with
/// `CRAMPET_RECORD_PROJECTION=1` to write the file again after a reducer or wording change.
struct PrototypeExportTests {
  /// What the prototype shows of a session: the sidebar row, the Runs row, the page header, its
  /// flows.
  struct Projection: Encodable, Equatable {
    struct Session: Encodable, Equatable {
      let id: String
      let title: String
      let age: String
      let statusLine: String
      let tone: String
      let startedAt: Date
      let setupLine: String
      let phase: String
      let durationSeconds: Double?
      /// The Runs table's Result, Flows and Duration columns.
      let resultTitle: String
      let flowsText: String
      let duration: String?
      let flows: [Flow]
    }
    struct Flow: Encodable, Equatable {
      let id: String
      let name: String?
      let status: String?
      let tone: String
      let durationMs: Int?
      let steps: Int
    }

    /// The fixture app's checkout, as the sidebar's header, places and footer show it.
    struct Project: Encodable, Equatable {
      let id: String
      let name: String
      let folder: String
      let device: String
      let os: String
      let flows: Int
      let environments: Int
    }

    /// The fixture app's flows as the Flows table and a flow's page show them.
    struct FlowFile: Encodable, Equatable {
      struct Step: Encodable, Equatable {
        let id: String
        let intent: String
        let action: String
        let detail: String?
        let selector: String?
        let fallbacks: [String]
        let grade: String?
        let isLocked: Bool
        let isOptional: Bool
        let note: String?
      }
      /// The flow's newest result among the recorded sessions, as `LastResultCell` words it.
      struct LastResult: Encodable, Equatable {
        let title: String
        let tone: String
        let finished: String
        let duration: String
        let stoppedAt: String?
      }
      /// A run of the canonical YAML, coloured as the app's editor colours it (`YAMLSyntax`).
      struct Span: Encodable, Equatable {
        let text: String
        let kind: String?
      }

      let id: String
      let name: String
      let intent: String
      let tags: [String]
      let environments: [String]
      let valueNames: [String]
      let secretNames: [String]
      let grade: String?
      let steps: [Step]
      let lastResult: LastResult?
      let yaml: [Span]
    }
    /// Each grade's letter and what it finds an element by, for the selector-debt summary.
    struct Grade: Encodable, Equatable {
      let grade: String
      let basis: String
    }

    let project: Project
    let flows: [FlowFile]
    let grades: [Grade]
    /// When the newest recording ended: ages are as old as they'd read then, so the file is the
    /// same on every run.
    let now: Date
    let sessions: [Session]
  }

  static let fixtures = ["fixture-flows", "boot-timeout", "cancelled-run", "orphaned-run"]

  static let output = SessionReplay.fixtureFolder("projected.json")
  /// The wording's dates in one zone and language, so the file is the same on every Mac.
  static let timeZone = TimeZone(identifier: "UTC")!
  static let locale = Locale(identifier: "en_US")

  @Test func theCommittedProjectionIsTheAppsOwn() async throws {
    var states: [(name: String, state: RunViewState)] = []
    for name in Self.fixtures {
      let session = SessionID()
      var state = RunViewState()
      for try await entry in await SessionReplay.fixture(name, as: session).events(session) {
        state.apply(entry)
      }
      states.append((name, state))
    }
    let now = try #require(states.compactMap { $0.state.endedAt ?? $0.state.startedAt }.max())
    let sessions = try states.map { name, state in
      let startedAt = try #require(state.startedAt, "\(name) has no start")
      let summary = SessionSummary(
        id: SessionID(), kind: .run, state: state.phase, startedAt: startedAt,
        endedAt: state.endedAt, run: state.run?.id,
        flows: state.results.map { SessionSummary.Flow(id: $0.flowID, status: $0.status) })
      return Projection.Session(
        id: name, title: summary.title(timeZone: Self.timeZone, locale: Self.locale),
        age: startedAt.age(at: now, timeZone: Self.timeZone, locale: Self.locale),
        statusLine: summary.statusLine, tone: "\(summary.tone)", startedAt: startedAt,
        setupLine: state.setupLine(timeZone: Self.timeZone, locale: Self.locale),
        phase: state.phase.rawValue,
        durationSeconds: state.duration.map { Double($0.components.seconds) },
        resultTitle: summary.resultTitle, flowsText: summary.flowsText,
        duration: summary.duration?.brief,
        flows: state.flows.map { flow in
          Projection.Flow(
            id: flow.id.rawValue, name: state.name(of: flow.id),
            status: flow.result.map { "\($0.status)" },
            tone: "\(flow.result?.status.tone ?? (flow.isLive ? .running : .neutral))",
            durationMs: flow.result?.durationMs, steps: flow.steps.count)
        })
    }.sorted { $0.startedAt > $1.startedAt }

    // …/packages/ui/Tests/FeaturesTests/PrototypeExportTests.swift
    let repo = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
      .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    let checkout = repo.appending(path: "fixtures/sample-ios-app/.crampet")
    let config = try ProjectConfig(
      yaml: String(contentsOf: checkout.appending(path: "crampet.yaml"), encoding: .utf8))
    let flowFiles =
      FileManager.default.enumerator(
        at: checkout.appending(path: "flows"), includingPropertiesForKeys: nil)?
      .compactMap { ($0 as? URL)?.lastPathComponent } ?? []
    // The sidebar's footer, as `SidebarFooter` words it.
    let project = Projection.Project(
      id: config.id.description, name: "sample-ios-app", folder: "fixtures/sample-ios-app",
      device: config.device.ios?.model ?? "No device",
      os: config.device.ios?.os.map { "iOS \($0)" } ?? "Newest iOS",
      flows: flowFiles.count { $0.hasSuffix(".yaml") },
      environments: config.environments.count)

    let flows = try await Engine().allFlows(
      Project(root: repo.appending(path: "fixtures/sample-ios-app"), config: config)
    )
    .map { flow in
      Projection.FlowFile(
        flow, lastResult: Self.lastResult(of: flow.id, in: states.map(\.state), now: now))
    }
    let grades = ElementSelector.Grade.allCases.map {
      Projection.Grade(grade: $0.rawValue, basis: $0.basis)
    }

    let encoder = JSONEncoder()
    encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
    encoder.dateEncodingStrategy = .iso8601
    let json =
      try encoder.encode(
        Projection(project: project, flows: flows, grades: grades, now: now, sessions: sessions))
      + Data("\n".utf8)

    if ProcessInfo.processInfo.environment["CRAMPET_RECORD_PROJECTION"] == "1" {
      try json.write(to: Self.output)
    }
    let committed = try? Data(contentsOf: Self.output)
    #expect(
      committed == json,
      """
      packages/ui/Fixtures/sessions/projected.json is out of date: run \
      `CRAMPET_RECORD_PROJECTION=1 swift test --package-path packages/ui \
      --filter PrototypeExportTests`
      """)
  }

  /// The newest recorded result of `flow`: what the run index would hold had these sessions run here.
  static func lastResult(
    of flow: FlowID, in states: [RunViewState], now: Date
  ) -> Projection.FlowFile.LastResult? {
    let runs = states.filter { $0.endedAt != nil }.sorted { $0.endedAt! > $1.endedAt! }
    for state in runs {
      guard let record = state.results.first(where: { $0.flowID == flow }) else { continue }
      // `LastResultCell` formats the time `.relative(presentation: .named, unitsStyle:
      // .abbreviated)` against the clock; this is that style against the projection's `now`.
      let relative = RelativeDateTimeFormatter()
      relative.dateTimeStyle = .named
      relative.unitsStyle = .abbreviated
      relative.locale = locale
      relative.calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        return calendar
      }()
      return .init(
        title: record.status.title, tone: "\(record.status.tone)",
        finished: relative.localizedString(for: state.endedAt!, relativeTo: now),
        duration: record.duration.brief, stoppedAt: record.stoppedAt?.description)
    }
    return nil
  }
}

extension PrototypeExportTests.Projection.FlowFile {
  init(_ flow: Flow, lastResult: LastResult?) {
    let row = FlowRow(flow: flow)
    let yaml = flow.yaml
    var spans: [Span] = []
    var cursor = yaml.startIndex
    for token in YAMLSyntax.tokens(in: yaml) {
      if cursor < token.range.lowerBound {
        spans.append(Span(text: String(yaml[cursor..<token.range.lowerBound]), kind: nil))
      }
      spans.append(Span(text: String(yaml[token.range]), kind: "\(token.kind)"))
      cursor = token.range.upperBound
    }
    if cursor < yaml.endIndex { spans.append(Span(text: String(yaml[cursor...]), kind: nil)) }
    self.init(
      id: flow.id.rawValue, name: flow.name, intent: flow.intent, tags: flow.tags,
      environments: flow.environments, valueNames: flow.valueNames, secretNames: flow.secretNames,
      grade: row.worstGrade?.rawValue,
      steps: row.steps.map { step in
        Step(
          id: step.id.rawValue, intent: step.intent, action: step.action, detail: step.detail,
          selector: step.selector, fallbacks: step.fallbacks, grade: step.grade?.rawValue,
          isLocked: step.isLocked, isOptional: step.isOptional, note: step.note)
      },
      lastResult: lastResult, yaml: spans)
  }
}
