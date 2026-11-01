import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation

/// A run session as JUnit XML, which CI systems read: one testcase per flow the run selected,
/// from the same fold as `crampet run`'s summary and the app (D51), so it says only what the log
/// says. Behaviour: docs/08-interfaces.md §4.
public struct JUnitReport: Sendable, Hashable {
  public let progress: RunProgress
  /// The flows the run selected, in order (`RunHandle.flows`).
  public let flows: [FlowID]
  public let skipped: [FlowLibrary.Restriction]
  /// Where the evidence paths point.
  public let folder: SessionFiles
  public let hostname: String

  public init(
    _ progress: RunProgress, flows: [FlowID], skipped: [FlowLibrary.Restriction] = [],
    folder: SessionFiles, hostname: String = JUnitReport.localHostname
  ) {
    self.progress = progress
    self.flows = flows
    self.skipped = skipped
    self.folder = folder
    self.hostname = hostname
  }

  /// This Mac's name, from `gethostname`: `ProcessInfo.hostName` can wait seconds on DNS.
  public static var localHostname: String {
    var name = [CChar](repeating: 0, count: 256)
    guard gethostname(&name, name.count) == 0 else { return "localhost" }
    return name.withUnsafeBufferPointer { String(cString: $0.baseAddress!) }
  }

  public var xml: String {
    let cases = testCases
    let counts = [
      ("tests", cases.count),
      ("failures", cases.count { $0.verdict.element == .failure }),
      ("errors", cases.count { $0.verdict.element == .error }),
      ("skipped", cases.count { $0.verdict.element == .skipped }),
    ].map { " \($0)=\"\($1)\"" }.joined()
    let time =
      progress.duration
      ?? cases.reduce(.zero) { $0 + ($1.duration ?? .zero) }
    // The strict JUnit XSD takes a UTC timestamp without a zone, and requires `hostname`, `id` and
    // `package` on a suite in `testsuites`.
    let timestamp = progress.startedAt.map {
      " timestamp=\"\($0.formatted(Self.timestamp))\""
    }
    let suite = "name=\"crampet\"\(counts) time=\"\(time.junitSeconds)\""
    let host = " hostname=\"\(hostname.attributeEscaped)\" id=\"0\" package=\"crampet\""
    var lines = [
      #"<?xml version="1.0" encoding="UTF-8"?>"#,
      "<testsuites \(suite)>",
      "  <testsuite \(suite)\(timestamp ?? "")\(host)>",
      "    <properties>",
    ]
    lines += properties.map {
      "      <property name=\"\($0.attributeEscaped)\" value=\"\($1.attributeEscaped)\"/>"
    }
    lines.append("    </properties>")
    lines += cases.flatMap(\.lines)
    if progress.state == .error, let error = progress.error {
      lines.append("    <system-err>\(error.details.textEscaped)</system-err>")
    }
    lines += ["  </testsuite>", "</testsuites>", ""]
    return lines.joined(separator: "\n")
  }

  private static let timestamp = Date.ISO8601FormatStyle(timeZone: .gmt).year().month().day()
    .dateTimeSeparator(.standard).time(includingFractionalSeconds: false)

  /// Writes `xml` to `file`, creating its folder.
  public func write(to file: URL) throws {
    do {
      try FileManager.default.createDirectory(
        at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
      try Data(xml.utf8).write(to: file, options: .atomic)
    } catch {
      throw CrampetError(
        code: .storageFailed,
        message: "Couldn't write the JUnit report to \(file.path(percentEncoded: false)): \(error)")
    }
  }

  /// Where and what the run ran against, once the device was ready, and the session's folder.
  private var properties: [(String, String)] {
    var properties: [(String, String)] = []
    if let setup = progress.run?.setup {
      properties += [
        ("device", setup.deviceName), ("os", "\(setup.osName) \(setup.osVersion)"),
        ("locale", "\(setup.locale)"),
      ]
      if let build = setup.build { properties.append(("app", build)) }
      if let environment = setup.environment { properties.append(("environment", environment)) }
      properties.append(("trigger", setup.trigger.rawValue))
    }
    properties.append(("session", folder.url.path(percentEncoded: false)))
    return properties
  }

  private var testCases: [TestCase] {
    let started = Dictionary(progress.flows.map { ($0.id, $0) }) { $1 }
    return flows.map { id in
      guard let flow = started[id] else { return TestCase(name: id.rawValue, verdict: notRun) }
      return testCase(flow)
    } + skipped.map { TestCase(name: $0.flow.rawValue, verdict: .skipped("\($0)")) }
  }

  private func testCase(_ flow: RunProgress.Flow) -> TestCase {
    let evidence = flow.evidence(in: folder)
    guard let result = flow.result else {
      // Stopped midway by a cancel or the session's error.
      let step = flow.steps.last
      let at = step.map { " at \($0.path)" } ?? ""
      var details = step.map { ["\($0.path): \($0.intent)"] } ?? []
      if let error = progress.error { details.append(error.details) }
      return TestCase(
        name: flow.id.rawValue, duration: nil,
        verdict: .problem(
          .error, type: sessionEnding, message: "stopped\(at) before it finished",
          details: (details + Self.lines(evidence: evidence)).joined(separator: "\n")))
    }
    let duration = Duration.milliseconds(result.durationMs)
    guard result.status != .passed else {
      return TestCase(name: flow.id.rawValue, duration: duration, verdict: .passed)
    }
    let at = result.stoppedAt.map { "at \($0)" }
    var details: [String] = []
    if let path = result.stoppedAt {
      details.append("\(path)" + (flow.intent(at: path).map { ": \($0)" } ?? ""))
    }
    if let error = result.error { details.append(error.details) }
    if let appState = result.appState, appState != .foreground {
      details.append("app: \(appState.rawValue)")
    }
    details += Self.lines(evidence: evidence)
    let type = result.error?.code.rawValue ?? result.status.rawValue
    let message = [at, result.error?.message].compactMap(\.self).joined(separator: ": ")
    let body = details.joined(separator: "\n")
    return TestCase(
      name: flow.id.rawValue, duration: duration,
      verdict: result.status == .failed
        ? .problem(
          .failure, type: type, message: message.isEmpty ? "failed" : message, details: body)
        : .problem(
          .error, type: type, message: message.isEmpty ? "couldn't go on" : message, details: body))
  }

  /// A flow the run didn't get to: an error when the run couldn't go on, so CI doesn't read a
  /// broken build as a green run; skipped when someone cancelled it.
  private var notRun: TestCase.Verdict {
    switch progress.state {
    case .cancelled:
      return .skipped("not run: the run was cancelled")
    case .completed:
      return .skipped("not run: the run was over")
    case .error, .abandoned, .queued, .building, .preparingDevice, .executing, nil:
      return .problem(
        .error, type: sessionEnding,
        message: "not run: " + (progress.error?.message ?? "the run ended early"),
        details: progress.error?.details ?? "")
    }
  }

  /// The type of a stopped or unrun flow's error: the session's error code, else how it ended.
  private var sessionEnding: String {
    progress.error?.code.rawValue ?? progress.state.map(\.rawValue) ?? "ended"
  }

  private static func lines(evidence: [String]) -> [String] {
    evidence.isEmpty ? [] : ["evidence:"] + evidence.map { "  \($0)" }
  }
}

extension JUnitReport {
  fileprivate struct TestCase {
    /// The element a testcase holds, named as JUnit names it.
    enum Element: String {
      case failure, error, skipped
    }

    enum Verdict {
      case passed
      /// A `failure` or an `error`.
      case problem(Element, type: String, message: String, details: String)
      case skipped(String)

      var element: Element? {
        switch self {
        case .passed: nil
        case .problem(let element, _, _, _): element
        case .skipped: .skipped
        }
      }
    }

    let name: String
    /// `nil` for a flow that didn't finish.
    var duration: Duration? = nil
    let verdict: Verdict

    var lines: [String] {
      let time = duration.map { " time=\"\($0.junitSeconds)\"" } ?? ""
      let open = "    <testcase name=\"\(name.attributeEscaped)\" classname=\"crampet\"\(time)"
      switch verdict {
      case .passed:
        return [open + "/>"]
      case .skipped(let message):
        return [
          open + ">", "      <skipped message=\"\(message.attributeEscaped)\"/>", "    </testcase>",
        ]
      case .problem(let element, let type, let message, let details):
        let element = element.rawValue
        return [
          open + ">",
          "      <\(element) message=\"\(message.attributeEscaped)\" type=\"\(type.attributeEscaped)\">"
            + "\(details.textEscaped)</\(element)>",
          "    </testcase>",
        ]
      }
    }
  }
}

extension CrampetError {
  /// `TARGET_NOT_FOUND: Nothing on screen matches …`, then its hint on a line of its own.
  fileprivate var details: String {
    "\(code.rawValue): \(message)" + (hint.map { "\nhint: \($0)" } ?? "")
  }
}

extension Duration {
  /// Seconds with milliseconds, `12.000`; never negative, as a wall clock can step back.
  fileprivate var junitSeconds: String {
    let (seconds, rest) = max(0, milliseconds).quotientAndRemainder(dividingBy: 1000)
    return String(format: "%d.%03d", seconds, rest)
  }
}

extension String {
  /// Escaped for an element's text. Characters XML 1.0 can't hold at all, even as references
  /// (most controls, such as an ANSI escape in a driver's message), become U+FFFD.
  fileprivate var textEscaped: String {
    escapingXML(["&": "&amp;", "<": "&lt;", ">": "&gt;"])
  }

  /// Escaped for a double-quoted attribute; line breaks and tabs as references, which attribute
  /// value normalisation would otherwise turn into spaces.
  fileprivate var attributeEscaped: String {
    escapingXML([
      "&": "&amp;", "<": "&lt;", ">": "&gt;", "\"": "&quot;", "'": "&apos;", "\n": "&#10;",
      "\r": "&#13;", "\t": "&#9;",
    ])
  }

  private func escapingXML(_ references: [Unicode.Scalar: String]) -> String {
    var escaped = ""
    escaped.reserveCapacity(utf8.count)
    for scalar in unicodeScalars {
      if let reference = references[scalar] {
        escaped += reference
      } else if scalar.isXMLCharacter {
        escaped.unicodeScalars.append(scalar)
      } else {
        escaped += "\u{FFFD}"
      }
    }
    return escaped
  }
}

extension Unicode.Scalar {
  /// XML 1.0's `Char` production (surrogates aren't scalars).
  fileprivate var isXMLCharacter: Bool {
    switch value {
    case 0x9, 0xA, 0xD, 0x20...0xFFFD, 0x10000...0x10FFFF: true
    default: false
    }
  }
}
