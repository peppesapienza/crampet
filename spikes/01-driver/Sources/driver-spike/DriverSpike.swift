import CrampetDevice
import CrampetDeviceIOS
import CrampetDriver
import CrampetPrimitives
import Foundation

/// Spike S1 scenario against the fixture app, on top of DeviceIOS: boots the simulator, builds and
/// starts the driver, runs the scenario and writes a Markdown report to `.build/spike-01/report.md`.
///
///     swift run --package-path spikes/01-driver driver-spike                     # opens DeviceHub
///     swift run --package-path spikes/01-driver driver-spike --step-delay-ms 1500 # watch it live
///     swift run --package-path spikes/01-driver driver-spike --headless           # CI
@main
@MainActor
struct DriverSpike {
  static let repo = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
  static let output = repo.appending(path: ".build/spike-01", directoryHint: .isDirectory)
  static let appID = "dev.crampet.fixtures.sampleapp"

  /// Pause after each action so a human can follow along in the simulator (`--step-delay-ms`).
  private static var stepDelay = Duration.zero
  private static var report: [String] = []

  static func main() async throws {
    let options = Options(CommandLine.arguments)
    stepDelay = .milliseconds(options.stepDelayMs)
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

    narrate("▸ Launching fixture app")
    try await lifecycle.install(app, on: device)
    try await lifecycle.launch(
      appID, on: device, arguments: ["-crampetSkipLogin"], environment: [:])

    narrate("▸ Starting driver (log: \(output.path)/driver.log)")
    let driver = DriverProcess(
      xctestrun: product.xctestrun, device: device,
      log: output.appending(path: "driver.log"), runner: runner)
    let clock = ContinuousClock()
    let launchedAt = clock.now
    let client = try await driver.start()
    let coldStart = clock.now - launchedAt

    narrate("▸ Running scenario")
    do {
      try await scenario(client, coldStart: coldStart)
    } catch {
      await driver.stop()
      throw error
    }
    await driver.stop()
    out("\nDriver stopped.")

    let file = output.appending(path: "report.md")
    try report.joined(separator: "\n").write(to: file, atomically: true, encoding: .utf8)
    narrate("▸ Report: \(file.path)")
  }

  private static func scenario(_ client: DriverClient, coldStart: Duration) async throws {
    let app = appID
    let clock = ContinuousClock()

    out("# Spike S1: CrampetDriver\n")

    // Cold start: from launching `xcodebuild test-without-building` to the first healthy response.
    let health = try await client.send(.health)
    out("## Health\n")
    out("- \(health.deviceName), iOS \(health.osVersion), driver \(health.driverVersion)")
    out("- Cold start: **\(String(format: "%.1f", Double(coldStart.ms) / 1000)) s**\n")

    let status = try await client.send(.activate, AppPayload(appId: app))
    precondition(status.state == .foreground, "Fixture app isn't in the foreground")

    // Snapshot latency and attribute fidelity.
    var roundTrips: [Int] = []
    var driverTimes: [Int] = []
    var snapshot: RawSnapshot!
    for _ in 0..<10 {
      let start = clock.now
      snapshot = try await client.send(.snapshot, SnapshotPayload(appId: app))
      roundTrips.append((clock.now - start).ms)
      driverTimes.append(snapshot.durationMs)
    }
    let nodes = snapshot.app.flattened
    out("## Snapshot (Home, 10 runs)\n")
    out("- Round trip: \(roundTrips.latencyStats); inside the driver: \(driverTimes.latencyStats)")
    out(
      "- Nodes: \(nodes.count); with identifier: \(nodes.filter { $0.identifier != nil }.count)")
    out("- Identifiers: \(nodes.compactMap(\.identifier).sorted().joined(separator: ", "))")
    out("- Element types: \(nodes.map(\.elementType.rawValue).histogram)")
    for id in ["tab.home", "home.greeting"] {
      out("- `\(id)` present: \(snapshot.app.first { $0.identifier == id } != nil)")
    }
    out()

    // Tap by label (no identifier) → sheet → tap by identifier → back. Measures act round trips.
    out("## Taps (5 × open/close the Details sheet)\n")
    var taps: [(String, ActResult, Int)] = []
    for _ in 0..<5 {
      let show = try await find(client, app) {
        $0.elementType == .button && $0.label == "Show details"
      }
      taps.append(("Show details (label)", try await tap(client, app, show, clock), 0))
      let close = try await waitFor(client, app) { $0.identifier == "details.close" }
      taps.append(("details.close (id)", try await tap(client, app, close, clock), 0))
      _ = try await waitFor(client, app) {
        $0.elementType == .button && $0.label == "Show details"
      }
    }
    let byTarget = Dictionary(grouping: taps, by: \.0)
    for (target, results) in byTarget.sorted(by: { $0.key < $1.key }) {
      let methods = results.map(\.1.method.rawValue).histogram
      out(
        "- \(target): \(results.map(\.1.durationMs).latencyStats) in the driver; methods: \(methods)"
      )
    }
    out()

    // Tab bar: no identifiers on tab items, so role + label (see docs/04 example flow).
    out("## Tab bar\n")
    let pay = try await find(client, app) { $0.elementType == .button && $0.label == "Pay" }
    let payResult = try await tap(client, app, pay, clock)
    let payVisible = (try? await waitFor(client, app) { $0.identifier == "tab.pay" }) != nil
    out(
      "- Tap \"Pay\": \(payResult.method.rawValue), \(payResult.durationMs) ms; `tab.pay` visible after: \(payVisible)"
    )
    let home = try await find(client, app) { $0.elementType == .button && $0.label == "Home" }
    _ = try await tap(client, app, home, clock)
    out()

    // The driver must refuse rather than guess.
    out("## Refusals\n")
    let missing = ElementQuery.identifier("does.not.exist")
    await expectFailure("Unknown identifier", .targetNotFound) {
      try await client.send(
        .act,
        ActPayload(
          appId: app, target: .element(query: missing, expectedFrame: nil), action: .tap,
          timeoutMs: 500))
    }
    let show = try await find(client, app) {
      $0.elementType == .button && $0.label == "Show details"
    }
    let showQuery = try show.query
    let shifted = Rect(
      x: show.frame.x, y: show.frame.y + 200, width: show.frame.width, height: show.frame.height)
    await expectFailure("Stale expectedFrame (+200 pt)", .targetMoved) {
      try await client.send(
        .act,
        ActPayload(
          appId: app, target: .element(query: showQuery, expectedFrame: shifted), action: .tap))
    }
    await expectFailure("Unimplemented action", .unsupported) {
      try await client.send(
        .act,
        ActPayload(
          appId: app, target: .element(query: showQuery, expectedFrame: show.frame),
          action: .doubleTap))
    }

  }

  private static func find(
    _ client: DriverClient, _ app: String, _ predicate: (RawNode) -> Bool
  ) async throws -> RawNode {
    let snapshot = try await client.send(.snapshot, SnapshotPayload(appId: app))
    guard let node = snapshot.app.first(where: predicate) else {
      throw SpikeError("Node not found")
    }
    return node
  }

  private static func waitFor(
    _ client: DriverClient, _ app: String, _ predicate: (RawNode) -> Bool
  ) async throws -> RawNode {
    for _ in 0..<50 {
      if let node = try? await find(client, app, predicate) { return node }
      try await Task.sleep(for: .milliseconds(100))
    }
    throw SpikeError("Timed out waiting for node")
  }

  private static func tap(
    _ client: DriverClient, _ app: String, _ node: RawNode, _ clock: ContinuousClock
  ) async throws -> ActResult {
    narrate("  → tap \(node.label ?? node.identifier ?? node.elementType.rawValue)")
    let query = try node.query
    let result = try await client.send(
      .act,
      ActPayload(
        appId: app, target: .element(query: query, expectedFrame: node.frame), action: .tap))
    try await Task.sleep(for: stepDelay)
    return result
  }

  /// Live progress on stderr, so it shows in the terminal but stays out of the report.
  private static func narrate(_ message: String) {
    FileHandle.standardError.write(Data("\(message)\n".utf8))
  }

  /// One line of the Markdown report: printed and kept for `report.md`.
  private static func out(_ line: String = "") {
    Swift.print(line)
    report.append(line)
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

  private static func expectFailure(
    _ name: String, _ expected: CrampetError.Code,
    _ operation: () async throws -> ActResult
  ) async {
    do {
      let result = try await operation()
      out("- ❌ \(name): expected \(expected.rawValue), got success (\(result.method.rawValue))")
    } catch let error as CrampetError {
      out(
        "- \(error.code == expected ? "✅" : "❌") \(name): \(error.code.rawValue): \(error.message)")
    } catch {
      out("- ❌ \(name): \(error)")
    }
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

extension [String] {
  /// Occurrences, most frequent first: `button×12, staticText×5`.
  var histogram: String {
    let counts: [(value: String, count: Int)] = Dictionary(grouping: self, by: { $0 })
      .map { (value: $0.key, count: $0.value.count) }
    let ordered = counts.sorted { lhs, rhs in
      lhs.count == rhs.count ? lhs.value < rhs.value : lhs.count > rhs.count
    }
    return ordered.map { "\($0.value)×\($0.count)" }.joined(separator: ", ")
  }
}
