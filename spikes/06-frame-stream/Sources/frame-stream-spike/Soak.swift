import CrampetDevice
import CrampetDeviceIOS
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import CrampetProcesses
import Foundation

// The soak #134's conclusion asked for before off-main capture is relied on: the fixture's flows
// with a stream running (F), and a long stream on its own (G).
extension FrameStreamSpike {
  static let soakStreamConfig = FrameClient.Config(mode: "background", scale: 0.5, quality: 0.6)

  // MARK: - F. The fixture's flows with an off-main stream

  static func soakFlows(
    _ frames: FrameClient, _ client: DriverClient, _ lifecycle: SimctlLifecycle,
    _ device: DeviceID, app: URL, _ report: inout Report
  ) async throws {
    let environment = ProcessInfo.processInfo.environment
    let rounds = environment["SPIKE_ROUNDS"].flatMap(Int.init) ?? 20
    let baselineRounds = environment["SPIKE_BASELINE_ROUNDS"].flatMap(Int.init) ?? 3
    narrate("▸ F. Fixture flows: \(baselineRounds) rounds without a stream, \(rounds) with one")

    let library = try FlowLibrary(files: try fixtureFlowFiles())
    let flows = try library.selecting(ids: [], environment: nil).flows
    let runner = Runner(
      app: AppUnderTest(appID: appID, build: app), device: device, lifecycle: lifecycle,
      flows: library)
    let driver = XCUITestUIDriver(client: client)
    let variables = Variables(
      values: ["TEST_USER_EMAIL": "qa@example.com"], runID: "spike", timestamp: "spike",
      platform: .ios, secret: { _ in "spike-password" })

    struct Round {
      var passed = 0
      var warnings = 0
      var durations: [FlowID: Int] = [:]
      var failures: [String] = []
    }
    func round() async -> Round {
      var round = Round()
      for flow in flows {
        do {
          let result = try await runner.run(
            flow, on: DeviceSession(appID: appID, driver: driver), variables: variables)
          round.durations[flow.id] = result.duration.ms
          round.warnings += result.steps.reduce(0) { $0 + $1.warnings.count }
          if result.status == .passed {
            round.passed += 1
          } else {
            let at = result.divergence.map { "\($0.path): \($0.error.message)" } ?? "?"
            round.failures.append("\(flow.id) \(at)")
          }
        } catch {
          round.failures.append("\(flow.id) threw \(error)")
        }
      }
      return round
    }

    var baseline: [Round] = []
    for index in 0..<baselineRounds {
      baseline.append(await round())
      narrate("  baseline \(index + 1): \(baseline.last!.passed)/\(flows.count)")
    }
    let poller = Poller(frames: frames, config: soakStreamConfig, maxFPS: nil)
    poller.start()
    var streamed: [Round] = []
    for index in 0..<rounds {
      streamed.append(await round())
      narrate("  streamed \(index + 1): \(streamed.last!.passed)/\(flows.count)")
    }
    let stream = poller.stop()

    let green = streamed.filter { $0.passed == flows.count }.count
    let baselineGreen = baseline.filter { $0.passed == flows.count }.count
    report.line("## F. The fixture's flows with an off-main stream running\n")
    report.line(
      """
      \(flows.count) flows per round through `Runner`, as `FixtureFlowsE2ETests` runs them. The \
      stream (background 0.5×, one request in flight, unthrottled) ran through every streamed \
      round: \(stream.count) frames in \(Int(stream.seconds)) s \
      (\((Double(stream.count) / max(stream.seconds, 1)).f(1)) fps), \(stream.errors) failed requests.
      """)
    report.line("")
    report.line("| | Rounds all green | Flows passed | Step warnings |")
    report.line("|---|---|---|---|")
    report.line(
      "| Without a stream | \(baselineGreen)/\(baseline.count) | \(baseline.map(\.passed).reduce(0, +))/\(baseline.count * flows.count) | \(baseline.map(\.warnings).reduce(0, +)) |"
    )
    report.line(
      "| With a stream | **\(green)/\(streamed.count)** | \(streamed.map(\.passed).reduce(0, +))/\(streamed.count * flows.count) | \(streamed.map(\.warnings).reduce(0, +)) |"
    )
    report.line("\n| Flow | Duration p50 without / with a stream (ms) |")
    report.line("|---|---|")
    for flow in flows {
      let without = baseline.compactMap { $0.durations[flow.id] }
      let with = streamed.compactMap { $0.durations[flow.id] }
      report.line("| \(flow.id) | \(without.p(50)) / \(with.p(50)) |")
    }
    let failures =
      (baseline.flatMap(\.failures).map { "without: \($0)" })
      + streamed.flatMap(\.failures).map { "with: \($0)" }
    if !failures.isEmpty {
      report.line("\nFailures:")
      for failure in failures { report.line("- \(failure)") }
    }
    report.line("")
  }

  static func fixtureFlowFiles() throws -> [String: String] {
    let root = fixture.appending(path: ".crampet/flows", directoryHint: .isDirectory)
    var files: [String: String] = [:]
    for path in try FileManager.default.subpathsOfDirectory(atPath: root.path)
    where path.hasSuffix(Flow.fileExtension) {
      files[path] = try String(contentsOf: root.appending(path: path), encoding: .utf8)
    }
    return files
  }

  // MARK: - G. A long stream on its own

  static func soakStream(
    _ frames: FrameClient, _ client: DriverClient, _ device: DeviceID, _ report: inout Report
  ) async throws {
    let minutes = ProcessInfo.processInfo.environment["SPIKE_SOAK_MINUTES"].flatMap(Int.init) ?? 30
    narrate("▸ G. Stream soak, \(minutes) min")
    let pid = try await runnerPID(device)
    report.line("## G. An off-main stream for \(minutes) minutes\n")
    report.line(
      "Background 0.5×, one request in flight, unthrottled. Per 5 minutes, then `health` and the runner's memory.\n"
    )
    report.line(
      "| Minutes | Frames | fps | Failed | Round trip p50 / p99 / max (ms) | health (ms) | Runner RSS (MB) |"
    )
    report.line("|---|---|---|---|---|---|---|")
    report.line("| 0 | | | | | | \(try await rssMB(pid)) |")

    let clock = ContinuousClock()
    let end = clock.now + .seconds(minutes * 60)
    var window: [Int] = []
    var failed = 0
    var windowStart = clock.now
    var elapsedMinutes = 0
    while clock.now < end {
      do {
        window.append(try await frames.frame(soakStreamConfig).roundTripMs)
      } catch {
        failed += 1
        try await Task.sleep(for: .milliseconds(200))
      }
      if clock.now - windowStart >= .seconds(300) || clock.now >= end {
        elapsedMinutes += Int((clock.now - windowStart).seconds / 60 + 0.5)
        let healthStart = clock.now
        let healthMs: String
        do {
          _ = try await client.send(.health, timeout: .seconds(10))
          healthMs = String((clock.now - healthStart).ms)
        } catch {
          healthMs = "failed: \(error)"
        }
        let fps = Double(window.count) / (clock.now - windowStart).seconds
        report.line(
          "| \(elapsedMinutes) | \(window.count) | \(fps.f(1)) | \(failed) | \(window.p(50)) / \(window.p(99)) / \(window.max() ?? -1) | \(healthMs) | \(try await rssMB(pid)) |"
        )
        narrate("  \(elapsedMinutes) min: \(window.count) frames, \(failed) failed")
        window = []
        failed = 0
        windowStart = clock.now
      }
    }
    report.line("")
  }

  static func rssMB(_ pid: Int32?) async throws -> String {
    guard let pid else { return "?" }
    let output = try await ProcessRunner().run(
      ProcessCommand(URL(filePath: "/bin/ps"), ["-o", "rss=", "-p", "\(pid)"]),
      timeout: .seconds(10), check: false)
    return Int(output.stdoutText.trimmingCharacters(in: .whitespacesAndNewlines)).map {
      String($0 / 1024)
    } ?? "?"
  }
}
