import CrampetDevice
import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

struct JUnitReportTests {
  static let folder = SessionFiles(
    url: URL(filePath: "/tmp/sessions/S1", directoryHint: .isDirectory))
  static let s1 = StepPath(rawValue: "s1")
  static let s2 = StepPath(rawValue: "s2")
  static let notFound = CrampetError(
    code: .targetNotFound, message: "Nothing matches home.greeting", hint: "Check the screen")

  @Test
  func oneTestcasePerFlowWithTheCounts() throws {
    let restriction = SessionEvent.SkippedFlow(flowID: "d", restrictedBy: "d", environments: ["qa"])
    let document = try Self.document(
      [.stateChanged(state: .executing, error: nil), Self.setup] + Self.flow("a", .passed)
        + Self.flow("b", .failed) + Self.flow("c", .error)
        + [.stateChanged(state: .completed, error: nil)],
      flows: ["a", "b", "c"], skipped: [restriction])

    let suites = try #require(document.rootElement())
    #expect(suites.name == "testsuites")
    #expect(suites.attributes?.isEmpty ?? true)
    let suite = try #require(suites.elements(forName: "testsuite").first)
    #expect(suite.attribute(forName: "tests")?.stringValue == "4")
    #expect(suite.attribute(forName: "failures")?.stringValue == "1")
    #expect(suite.attribute(forName: "errors")?.stringValue == "1")
    #expect(suite.attribute(forName: "skipped")?.stringValue == "1")
    #expect(suite.elements(forName: "system-out").count == 1)
    #expect(suite.elements(forName: "system-err").count == 1)
    #expect(suite.attribute(forName: "timestamp")?.stringValue == "2001-01-01T00:00:00")
    #expect(suite.attribute(forName: "id")?.stringValue == "0")
    #expect(suite.attribute(forName: "package")?.stringValue == "crampet")
    #expect(suite.attribute(forName: "hostname")?.stringValue?.isEmpty == false)
    let cases = suite.elements(forName: "testcase")
    #expect(cases.map { $0.attribute(forName: "name")?.stringValue } == ["a", "b", "c", "d"])
    #expect(cases[0].attribute(forName: "time")?.stringValue == "12.000")
    #expect(cases[0].childCount == 0)
    #expect(cases[1].elements(forName: "failure").count == 1)
    #expect(cases[2].elements(forName: "error").count == 1)
    #expect(
      cases[3].elements(forName: "skipped").first?.attribute(forName: "message")?.stringValue
        == "it runs only in `qa`")

    let properties = try #require(suite.elements(forName: "properties").first)
      .elements(forName: "property")
      .map {
        (
          $0.attribute(forName: "name")?.stringValue ?? "",
          $0.attribute(forName: "value")?.stringValue ?? ""
        )
      }
    #expect(properties.contains { $0 == ("device", "iPhone 17") })
    #expect(properties.contains { $0 == ("os", "iOS 27.0") })
    #expect(properties.contains { $0 == ("session", "/tmp/sessions/S1/") })
  }

  @Test
  func aFailureCarriesTheStepTheCodeAndTheEvidence() throws {
    let document = try Self.document(
      Self.flow("a", .failed) + [.stateChanged(state: .completed, error: nil)], flows: ["a"])
    let failure = try #require(document.nodes(forXPath: "//testcase/failure").first as? XMLElement)

    #expect(failure.attribute(forName: "type")?.stringValue == "TARGET_NOT_FOUND")
    #expect(
      failure.attribute(forName: "message")?.stringValue == "at s2: Nothing matches home.greeting")
    #expect(
      failure.stringValue == """
        s2: Home greets the user
        TARGET_NOT_FOUND: Nothing matches home.greeting
        hint: Check the screen
        evidence:
          /tmp/sessions/S1/artifacts/a/divergence.png
          /tmp/sessions/S1/artifacts/a/
        """)
  }

  /// A build that fails runs no flow: CI must see errors, not an empty green report.
  @Test
  func flowsARunDidntGetToAreErrorsUnlessCancelled() throws {
    let failed = CrampetError(code: .buildFailed, message: "The build failed")
    let errored = try Self.document(
      [.stateChanged(state: .building, error: nil), .stateChanged(state: .error, error: failed)],
      flows: ["a"])
    let error = try #require(errored.nodes(forXPath: "//testcase/error").first as? XMLElement)
    #expect(error.attribute(forName: "type")?.stringValue == "BUILD_FAILED")
    #expect(error.attribute(forName: "message")?.stringValue == "not run: The build failed")
    #expect(
      try errored.nodes(forXPath: "//testsuite/system-err").first?.stringValue
        == "BUILD_FAILED: The build failed")

    let cancelled = try Self.document(
      Self.flow("a", .passed) + [
        .runFlowStarted(flowID: "b"),
        .runStepStarted(path: Self.s1, flowID: "b", intent: "Open the screen"),
        .stateChanged(state: .cancelled, error: nil),
      ], flows: ["a", "b", "c"])
    let stopped = try #require(
      cancelled.nodes(forXPath: "//testcase[@name='b']/error").first as? XMLElement)
    #expect(stopped.attribute(forName: "type")?.stringValue == "cancelled")
    #expect(
      stopped.attribute(forName: "message")?.stringValue == "stopped at s1 before it finished")
    #expect(
      try cancelled.nodes(forXPath: "//testcase[@name='c']/skipped/@message").first?.stringValue
        == "not run: the run was cancelled")
  }

  /// The strict Ant/Jenkins JUnit XSD, which a real run's report was validated against: no
  /// attributes on `testsuites`, and a suite of properties, testcases, `system-out`, `system-err`.
  @Test(arguments: runs)
  func everyRunMatchesTheStrictSchemasShape(_ events: [SessionEvent]) throws {
    let restriction = SessionEvent.SkippedFlow(flowID: "d", restrictedBy: "d", environments: ["qa"])
    let document = try Self.document(
      [Self.setup] + events, flows: ["a", "b", "c"], skipped: [restriction])
    let suites = try #require(document.rootElement())

    #expect(suites.attributes?.isEmpty ?? true)
    let suite = try #require(suites.elements(forName: "testsuite").first)
    for name in ["name", "tests", "failures", "errors", "time", "hostname", "id", "package"] {
      #expect(suite.attribute(forName: name) != nil, "\(name)")
    }
    let children = (suite.children ?? []).compactMap(\.name)
    #expect(
      children == ["properties"] + Array(repeating: "testcase", count: 4) + [
        "system-out", "system-err",
      ])
  }

  @Test
  func textAndAttributesAreEscaped() throws {
    let nasty = CrampetError(
      code: .assertionFailed,
      message: "Expected \"<Hello & 'welcome'>\"\nbut saw ]]> \u{1B}[31mred\u{7}")
    let document = try Self.document(
      [
        .runFlowStarted(flowID: "a"),
        .runStepStarted(path: Self.s1, flowID: "a", intent: "Greets <you> & \"me\""),
        .runFlowFinished(
          result: .init(
            flowID: "a", status: .failed, durationMs: 5, stoppedAt: Self.s1, error: nasty,
            appState: nil)),
        .stateChanged(state: .completed, error: nil),
      ], flows: ["a"])
    let failure = try #require(document.nodes(forXPath: "//failure").first as? XMLElement)

    #expect(
      failure.attribute(forName: "message")?.stringValue
        == "at s1: Expected \"<Hello & 'welcome'>\"\nbut saw ]]> \u{FFFD}[31mred\u{FFFD}")
    #expect(failure.stringValue?.hasPrefix("s1: Greets <you> & \"me\"\n") == true)
    let xml = JUnitReport(
      Self.progress([.runSelected(flows: ["a&b"], skipped: [])]), folder: Self.folder
    ).xml
    #expect(xml.contains(#"<testcase name="a&amp;b" classname="crampet">"#), "\(xml)")
  }

  @Test
  func writesTheFileCreatingItsFolder() throws {
    let folder = FileManager.default.temporaryDirectory
      .appending(path: "junit-\(UUID().uuidString)", directoryHint: .isDirectory)
    defer { try? FileManager.default.removeItem(at: folder) }
    let file = folder.appending(path: "reports/crampet.xml")
    let report = JUnitReport(Self.progress(Self.flow("a", .passed)), folder: Self.folder)

    try report.write(to: file)
    #expect(try String(contentsOf: file, encoding: .utf8) == report.xml)
  }

  // MARK: - Support

  /// A run that completed with every verdict, one whose build failed, and one cancelled.
  static let runs: [[SessionEvent]] = {
    let completed: [SessionEvent] =
      flow("a", .passed) + flow("b", .failed) + flow("c", .error)
      + [.stateChanged(state: .completed, error: nil)]
    let failed = CrampetError(code: .buildFailed, message: "No build")
    let cancelled: [SessionEvent] =
      flow("a", .passed) + [.stateChanged(state: .cancelled, error: nil)]
    return [completed, [.stateChanged(state: .error, error: failed)], cancelled]
  }()

  static let setup = SessionEvent.runStarted(
    runID: RunID(), projectID: ProjectID(rawValue: "p1"),
    setup: Run.Setup(
      platform: .ios, deviceName: "iPhone 17", osName: "iOS", osVersion: OSVersion([27, 0]),
      locale: DeviceLocale(rawValue: "en_US")!, build: "abc123", revision: nil, trigger: .ci,
      environment: nil, healMode: .off),
    flows: [])

  /// The report of a run that selected `flows` and skipped `skipped`, then logged `events`.
  static func document(
    _ events: [SessionEvent], flows: [FlowID], skipped: [SessionEvent.SkippedFlow] = []
  ) throws -> XMLDocument {
    let selected = SessionEvent.runSelected(flows: flows, skipped: skipped)
    let xml = JUnitReport(Self.progress([selected] + events), folder: folder).xml
    return try XMLDocument(xmlString: xml)
  }

  static func progress(_ events: [SessionEvent]) -> RunProgress {
    var progress = RunProgress()
    for (index, event) in events.enumerated() {
      progress.apply(
        SessionEntry(
          seq: index + 1, at: Date(timeIntervalSinceReferenceDate: 0), event: event))
    }
    return progress
  }

  /// A flow's events: step s1 passes; then, unless the flow passed, s2 stops it.
  static func flow(_ id: FlowID, _ status: RunResult.Status) -> [SessionEvent] {
    var events: [SessionEvent] = [
      .runFlowStarted(flowID: id),
      .runStepStarted(path: s1, flowID: id, intent: "Open the sign-in screen"),
      .runStepResult(
        step: .init(
          path: s1, flowID: id, status: .passed, durationMs: 400, warnings: [], error: nil)),
      .artifactCreated(path: "\(id)/001-s1.snapshot.json"),
    ]
    if status != .passed {
      events += [
        .runStepStarted(path: s2, flowID: id, intent: "Home greets the user"),
        .runStepResult(
          step: .init(
            path: s2, flowID: id, status: .failed, durationMs: 10_000, warnings: [],
            error: notFound)),
        .artifactCreated(path: "\(id)/divergence.png"),
      ]
    }
    events.append(
      .runFlowFinished(
        result: .init(
          flowID: id, status: status, durationMs: 12_000, stoppedAt: status == .passed ? nil : s2,
          error: status == .passed ? nil : notFound, appState: .foreground)))
    return events
  }
}
