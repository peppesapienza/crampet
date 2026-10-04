import CrampetDevice
import CrampetDeviceIOS
import CrampetDriver
import CrampetPrimitives
import CrampetProcesses
import Foundation

// The spike drives CrampetDriver's wire types directly; CrampetDevice has its own platform-neutral
// ElementQuery and ElementAction since S5.
typealias ElementQuery = CrampetDriver.ElementQuery
typealias ElementAction = CrampetDriver.ElementAction

/// Spike S1: two user journeys on the fixture app, driven through DeviceIOS. Boots the simulator,
/// builds and starts the driver, runs the journeys and writes a Markdown report to
/// `.build/spike-01/report.md`.
///
///     spikes/01-driver/run.sh                      # opens DeviceHub
///     spikes/01-driver/run.sh --step-delay-ms 1500 # watch it live
///     spikes/01-driver/run.sh --headless           # CI
@main
@MainActor
struct DriverSpike {
  static let repo = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
  static let output = repo.appending(path: ".build/spike-01", directoryHint: .isDirectory)
  static let appID = "dev.crampet.fixtures.sampleapp"

  static func main() async throws {
    let options = Options(CommandLine.arguments)
    let runner = ProcessRunner()
    let lifecycle = SimctlLifecycle(runner: runner)

    let device = try await lifecycle.boot(DeviceSpec(name: options.deviceName))
    narrate("▸ Simulator \(options.deviceName) (\(device))")
    if !options.headless, let viewer = try await Xcode.current(runner: runner).deviceViewerApp() {
      _ = try? await runner.run(
        ProcessCommand(
          URL(filePath: "/usr/bin/open"),
          [viewer.path, "--args", "-CurrentDeviceUDID", device.rawValue]))
    }

    narrate("▸ Building fixture app and driver")
    let app = try await buildFixture(device: device, runner: runner)
    let product = try await DriverBuild(
      sourceRoot: repo, cacheRoot: output.appending(path: "drivers"), runner: runner
    ).build()
    try? await lifecycle.uninstall(appID, on: device)  // fresh permissions and state every run
    try await lifecycle.install(app, on: device)

    narrate("▸ Starting driver (log: \(output.path)/driver.log)")
    let driver = DriverProcess(
      xctestrun: product.xctestrun, device: device,
      log: output.appending(path: "driver.log"), runner: runner)
    let clock = ContinuousClock()
    let launchedAt = clock.now
    let client = try await driver.start()
    let health = try await client.send(.health)

    var report = Report()
    report.line("# Spike S1: CrampetDriver\n")
    report.line("- \(health.deviceName), iOS \(health.osVersion), driver \(health.driverVersion)")
    report.line("- Driver cold start: **\((clock.now - launchedAt).ms) ms**\n")

    let journeys: [(String, [String], (Journey) async throws -> Void)] = [
      (
        "Sign in and generate a single-use card",
        ["-crampetTestMode", "-crampetDisableAnimations"], signInAndGenerateCard
      ),
      (
        "Show details, then sign out", ["-crampetSkipLogin", "-crampetDisableAnimations"],
        detailsThenSignOut
      ),
      (
        "Tap a button while the layout shifts",
        ["-crampetSkipLogin", "-crampetDisableAnimations"], tapWhileLayoutShifts
      ),
    ]
    var passed = true
    for (name, arguments, steps) in journeys {
      narrate("▸ \(name)")
      try await lifecycle.launch(appID, on: device, arguments: arguments, environment: [:])
      let journey = Journey(client: client, stepDelay: .milliseconds(options.stepDelayMs))
      do {
        try await journey.waitForForeground()
        try await steps(journey)
      } catch {
        journey.fail(error)
        passed = false
        if let screenshot = try? await client.send(.screenshot) {
          try? screenshot.png.write(to: output.appending(path: "failure-\(report.journeys).png"))
        }
      }
      report.add(name, journey)
    }
    await driver.stop()

    let file = output.appending(path: "report.md")
    try report.text.write(to: file, atomically: true, encoding: .utf8)
    print(report.text)
    narrate("▸ Report: \(file.path)")
    if !passed { exit(1) }
  }

  /// login → home → pay → scroll → single-use card → generate.
  private static func signInAndGenerateCard(_ journey: Journey) async throws {
    try await journey.tap(.identifier("welcome.signIn"))
    try await journey.type("qa@example.com", into: .identifier("signIn.email"))
    try await journey.type("owner@example.com", into: .identifier("signIn.email"), replace: true)
    let email = try await journey.waitFor(.identifier("signIn.email"))
    guard email.value == "owner@example.com" else {
      throw SpikeError("Replace left \"\(email.value ?? "")\" in the email field")
    }
    try await journey.type("hunter2", into: .identifier("signIn.password"))
    try await journey.tap(.label("Continue").type(.button))
    try await journey.dismissPrompt(timeoutMs: 5000)  // iOS offers to save the password
    try await journey.waitFor(.identifier("tab.home"), timeoutMs: 10_000)
    try await journey.tap(.label("Pay").type(.button))
    let card = ElementQuery.label("Single-use card").type(.button)
    try await journey.scroll(to: card)
    try await journey.tap(card)
    try await journey.tap(.label("Got it").type(.button))  // explainer, first visit only
    try await journey.tap(.identifier("suc.generate"))
    let number = try await journey.waitFor(.identifier("suc.cardNumber"), timeoutMs: 8000)
    guard number.label?.hasSuffix("4242") == true else {
      throw SpikeError("Unexpected card number \(number.label ?? "nil")")
    }
    // Wrong-target test: a toast covers "Done" for 3 s. A tap must be refused, not swallowed.
    let done = ElementQuery.identifier("suc.done")
    try await journey.waitFor(.identifier("toast.message"))
    try await journey.expectRefusal(.targetNotHittable, tapping: done, timeoutMs: 300)
    try await journey.waitFor(.identifier("suc.cardNumber"), timeoutMs: 0)
    try await journey.tap(done, timeoutMs: 5000, name: "wait out the toast, then tap \(done)")
    try await journey.waitFor(card)
  }

  /// already signed in → home → show details → close → settings → sign out.
  private static func detailsThenSignOut(_ journey: Journey) async throws {
    try await journey.waitFor(.identifier("home.greeting"))
    try await journey.tap(.label("Show details").type(.button))
    try await journey.tap(.identifier("details.close"))
    try await journey.tap(.label("Settings").type(.button))
    try await journey.tap(.identifier("settings.signOut"))
    try await journey.waitFor(.identifier("welcome.signIn"))
  }

  /// already signed in → settings → layout shift → tap "Pay now" while "Decline" keeps taking
  /// its place.
  private static func tapWhileLayoutShifts(_ journey: Journey) async throws {
    try await journey.tap(.label("Settings").type(.button))
    try await journey.tap(.identifier("settings.layoutShift"))
    try await journey.tapWhileShifting(
      .identifier("shift.pay"), rounds: 100, counter: .identifier("shift.taps"))
  }

  /// Live progress on stderr, so it shows in the terminal but stays out of the report.
  static func narrate(_ message: String) {
    FileHandle.standardError.write(Data("\(message)\n".utf8))
  }

  /// `xcodebuild build` of the fixture app into `.build/spike-01/dd-fixture`.
  private static func buildFixture(device: DeviceID, runner: ProcessRunner) async throws -> URL {
    let derivedData = output.appending(path: "dd-fixture")
    _ = try await runner.run(
      .xcrun([
        "xcodebuild", "build", "-quiet",
        "-project", repo.appending(path: "fixtures/sample-ios-app/SampleApp.xcodeproj").path,
        "-scheme", "SampleApp",
        "-destination", "id=\(device.rawValue)",
        "-derivedDataPath", derivedData.path,
      ]),
      timeout: .seconds(900))
    return derivedData.appending(path: "Build/Products/Debug-iphonesimulator/SampleApp.app")
  }
}

/// Runs the steps of one journey through the driver and records each one.
@MainActor
final class Journey {
  struct Step {
    let name: String
    let durationMs: Int
    /// How the driver acted (`element`, `coordinateAtResolvedFrame`), or a note.
    let detail: String
  }

  private let client: DriverClient
  private let stepDelay: Duration
  private let clock = ContinuousClock()
  private(set) var steps: [Step] = []
  private(set) var failure: String?

  init(client: DriverClient, stepDelay: Duration) {
    self.client = client
    self.stepDelay = stepDelay
  }

  func tap(_ query: ElementQuery, timeoutMs: Int = 5000, name: String? = nil) async throws {
    try await act(.tap, query, name: name ?? "tap \(query)", timeoutMs: timeoutMs)
  }

  /// Taps `query` and expects the driver to refuse with `code` (and so not to tap anything).
  func expectRefusal(_ code: CrampetError.Code, tapping query: ElementQuery, timeoutMs: Int)
    async throws
  {
    let start = clock.now
    do {
      let result = try await client.send(
        .act,
        ActPayload(
          appId: DriverSpike.appID, target: .element(query: query, expectedFrame: nil),
          action: .tap, timeoutMs: timeoutMs))
      throw SpikeError("Expected \(code.rawValue), but the driver tapped (\(result.method))")
    } catch let error as CrampetError where error.code == code {
      record("refuse tap \(query)", start, "\(code.rawValue): \(error.message)")
    }
  }

  /// Taps `query` `rounds` times while the layout keeps shifting, every other time with the frame
  /// from a fresh snapshot (as the host will), then checks the app's tap `counter` ("Pay now: N,
  /// Decline: M"): every accepted tap must have reached `query`, and nothing else.
  func tapWhileShifting(_ query: ElementQuery, rounds: Int, counter: ElementQuery) async throws {
    let start = clock.now
    var tapped: [Int] = []
    var moved = 0
    for round in 0..<rounds {
      var expectedFrame: Rect?
      if round.isMultiple(of: 2) {
        let snapshot = try await client.send(.snapshot, SnapshotPayload(appId: DriverSpike.appID))
        expectedFrame = snapshot.app.first(where: query.matches)?.frame
      }
      let tapStart = clock.now
      do {
        _ = try await client.send(
          .act,
          ActPayload(
            appId: DriverSpike.appID, target: .element(query: query, expectedFrame: expectedFrame),
            action: .tap))
        tapped.append((clock.now - tapStart).ms)
      } catch let error as CrampetError where error.code == .targetMoved {
        moved += 1
      }
    }

    let snapshot = try await client.send(.snapshot, SnapshotPayload(appId: DriverSpike.appID))
    let counts = snapshot.app.first(where: counter.matches)?.label ?? "no counter"
    let detail =
      "\(tapped.count) tapped, \(moved) refused TARGET_MOVED; app counted \"\(counts)\"; "
      + "taps \(tapped.latencyStats)"
    record("\(rounds) taps on \(query) while the layout shifts", start, detail)
    guard counts == "Pay now: \(tapped.count), Decline: 0" else {
      throw SpikeError("Wrong-target or lost taps: \(detail)")
    }
  }

  func type(_ text: String, into query: ElementQuery, replace: Bool = false) async throws {
    try await act(
      .typeText(text: text, replace: replace), query,
      name: "\(replace ? "replace" : "type") into \(query)")
  }

  func scroll(to query: ElementQuery) async throws {
    try await act(.scrollIntoView, query, name: "scroll to \(query)", timeoutMs: 15_000)
  }

  /// Dismisses an alert-style prompt if one shows up within `timeoutMs`.
  func dismissPrompt(timeoutMs: Int) async throws {
    let start = clock.now
    let shown = try await client.send(
      .alert, AlertPayload(action: .get, appId: DriverSpike.appID, timeoutMs: timeoutMs))
    guard let prompt = shown.alert else {
      record("no prompt to dismiss", start, "none within \(timeoutMs) ms")
      return
    }
    _ = try await client.send(.alert, AlertPayload(action: .dismiss, appId: DriverSpike.appID))
    record(
      "dismiss \"\(prompt.title ?? "prompt")\"", start, prompt.buttons.joined(separator: " / "))
  }

  /// Waits for the app just launched to reach the foreground: `simctl launch` returns before
  /// XCTest sees it there.
  func waitForForeground(timeoutMs: Int = 10_000) async throws {
    let start = clock.now
    let deadline = start + .milliseconds(timeoutMs)
    while true {
      let status = try await client.send(.appState, AppPayload(appId: DriverSpike.appID))
      if status.state == .foreground {
        record("wait for the app in the foreground", start, "foreground")
        return
      }
      guard clock.now < deadline else {
        throw SpikeError("The app is \(status.state), not in the foreground after \(timeoutMs) ms")
      }
      try await Task.sleep(for: .milliseconds(100))
    }
  }

  /// Polls snapshots until an element matching `query` shows up.
  @discardableResult
  func waitFor(_ query: ElementQuery, timeoutMs: Int = 5000) async throws -> RawNode {
    let start = clock.now
    let deadline = start + .milliseconds(timeoutMs)
    while true {
      let snapshot = try await client.send(.snapshot, SnapshotPayload(appId: DriverSpike.appID))
      if let node = snapshot.app.first(where: query.matches) {
        record("wait for \(query)", start, "visible")
        return node
      }
      guard clock.now < deadline else {
        let ids = snapshot.app.flattened.compactMap { $0.identifier ?? $0.label }
          .joined(separator: ", ")
        throw SpikeError("\(query) didn't appear within \(timeoutMs) ms (on screen: \(ids))")
      }
      try await Task.sleep(for: .milliseconds(200))
    }
  }

  func fail(_ error: any Error) {
    failure = "\(error)"
    DriverSpike.narrate("  ✗ \(error)")
  }

  private func act(
    _ action: ElementAction, _ query: ElementQuery, name: String, timeoutMs: Int = 5000
  ) async throws {
    let start = clock.now
    let result = try await client.send(
      .act,
      ActPayload(
        appId: DriverSpike.appID, target: .element(query: query, expectedFrame: nil),
        action: action, timeoutMs: timeoutMs))
    record(name, start, result.method.rawValue)
    try await Task.sleep(for: stepDelay)
  }

  private func record(_ name: String, _ start: ContinuousClock.Instant, _ detail: String) {
    let step = Step(name: name, durationMs: (clock.now - start).ms, detail: detail)
    steps.append(step)
    DriverSpike.narrate("  → \(name): \(detail), \(step.durationMs) ms")
  }
}

/// The Markdown report.
struct Report {
  private(set) var text = ""
  private(set) var journeys = 0

  mutating func line(_ line: String = "") {
    text += line + "\n"
  }

  @MainActor
  mutating func add(_ name: String, _ journey: Journey) {
    journeys += 1
    let total = journey.steps.map(\.durationMs).reduce(0, +)
    line("## \(journey.failure == nil ? "✅" : "❌") \(name) (\(total) ms)\n")
    line("| Step | Method | ms |")
    line("|---|---|---|")
    for step in journey.steps {
      line("| \(step.name) | \(step.detail) | \(step.durationMs) |")
    }
    if let failure = journey.failure { line("\n**Failed:** \(failure)") }
    let taps = journey.steps.filter { $0.name.hasPrefix("tap") }.map(\.durationMs)
    if !taps.isEmpty { line("\nTaps: \(taps.latencyStats)") }
    let methods = journey.steps.map(\.detail)
    let fallbacks = methods.filter { $0 == ActResult.Method.coordinateAtResolvedFrame.rawValue }
    let acts = fallbacks.count + methods.filter { $0 == ActResult.Method.element.rawValue }.count
    line("Coordinate fallback: \(fallbacks.count) of \(acts) actions")
    line()
  }
}

extension ElementQuery {
  /// Whether a snapshot node has every attribute this query sets (`index` is ignored).
  func matches(_ node: RawNode) -> Bool {
    (elementType.map { $0 == node.elementType } ?? true)
      && (identifier.map { $0 == node.identifier } ?? true)
      && (label.map { $0 == node.label } ?? true)
      && (text.map { $0 == node.title || $0 == node.label } ?? true)
  }
}

struct Options {
  let deviceName: String
  let stepDelayMs: Int
  let headless: Bool

  init(_ arguments: [String]) {
    func value(_ flag: String) -> String? {
      guard let index = arguments.firstIndex(of: flag), arguments.indices.contains(index + 1)
      else { return nil }
      return arguments[index + 1]
    }
    deviceName = value("--device-name") ?? "iPhone 17"
    stepDelayMs = value("--step-delay-ms").flatMap(Int.init) ?? 0
    headless = arguments.contains("--headless")
  }
}

struct SpikeError: Error, CustomStringConvertible {
  let description: String
  init(_ description: String) { self.description = description }
}

extension RawNode {
  var flattened: [RawNode] { [self] + children.flatMap(\.flattened) }

  func first(where predicate: (RawNode) -> Bool) -> RawNode? {
    if predicate(self) { return self }
    for child in children {
      if let match = child.first(where: predicate) { return match }
    }
    return nil
  }

  /// The identity the host would send: identifier when present, otherwise type + label.
  var query: ElementQuery {
    get throws(SpikeError) {
      if let identifier { return ElementQuery.identifier(identifier).type(elementType) }
      guard let label else { throw SpikeError("\(elementType) has no identifier or label") }
      return ElementQuery.label(label).type(elementType)
    }
  }
}

extension Duration {
  var ms: Int { Int(components.seconds * 1000 + components.attoseconds / 1_000_000_000_000_000) }
}

extension [Int] {
  /// Millisecond samples as `median … ms, p90 … ms, max … ms`.
  var latencyStats: String {
    let sorted = sorted()
    guard let max = sorted.last else { return "n/a" }
    let median = sorted[sorted.count / 2]
    let p90 = sorted[Swift.min(sorted.count - 1, Int(Double(sorted.count) * 0.9))]
    return "median \(median) ms, p90 \(p90) ms, max \(max) ms"
  }
}
