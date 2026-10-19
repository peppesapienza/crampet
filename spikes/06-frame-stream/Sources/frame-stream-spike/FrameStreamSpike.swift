import CoreGraphics
import CrampetDevice
import CrampetDeviceIOS
import CrampetDriver
import CrampetPrimitives
import CrampetProcesses
import CrampetProjects
import Foundation
import ImageIO
import Synchronization

typealias ElementQuery = CrampetDriver.ElementQuery

/// Spike #134: frames streamed by CrampetDriver for the app's live mirror. Boots its own
/// simulator, builds the fixture and the driver (with the spike's `/v1/spike/frame`), then
/// measures capture cost, frame rate, tap-to-frame latency, driver CPU and the cost to `snapshot`
/// and `act`. Writes `.build/spike-06/report.md`.
@main
struct FrameStreamSpike {
  static let repo = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
  static let output = repo.appending(path: ".build/spike-06", directoryHint: .isDirectory)
  static let fixture = repo.appending(path: "fixtures/sample-ios-app", directoryHint: .isDirectory)
  static let appID = "dev.crampet.fixtures.sampleapp"

  static func main() async throws {
    let arguments = CommandLine.arguments
    let deviceName =
      arguments.firstIndex(of: "--device-name").map { arguments[$0 + 1] }
      ?? "Crampet frame-stream spike"
    try FileManager.default.createDirectory(
      at: output.appending(path: "frames"), withIntermediateDirectories: true)

    let runner = ProcessRunner()
    let lifecycle = SimctlLifecycle(runner: runner)
    let device = try await lifecycle.boot(DeviceSpec(name: deviceName)).id
    narrate("▸ Simulator \(deviceName) (\(device))")

    narrate("▸ Building the fixture and the driver")
    let config = try ProjectConfig(
      yaml: String(contentsOf: fixture.appending(path: ".crampet/crampet.yaml"), encoding: .utf8))
    let strategy = XcodeBuildStrategy(buildsRoot: output.appending(path: "builds"), runner: runner)
    let build = try await strategy.build(
      .ios(config.targets.ios!), of: config.id, at: fixture, force: false)
    let product = try await DriverBuild(
      sourceRoot: repo, cacheRoot: output.appending(path: "driver"), runner: runner
    ).build()
    try? await lifecycle.uninstall(appID, on: device)
    try await lifecycle.install(build.artifact, on: device)
    try await lifecycle.launch(
      appID, on: device, arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"],
      environment: [:])

    narrate("▸ Starting the driver")
    let driver = DriverProcess(
      xctestrun: product.xctestrun, device: device, log: output.appending(path: "driver.log"),
      runner: runner)
    let client = try await driver.start()
    let health = try await client.send(.health)
    let frames = FrameClient(baseURL: client.baseURL)
    var report = Report()
    report.line("# Spike #134: frames from CrampetDriver\n")
    report.line(
      "- \(health.deviceName), iOS \(health.osVersion), \(Date.now.formatted(.iso8601))\n")

    // SPIKE_PHASES=CDE runs only those; each phase's failure is reported and the next one runs.
    let phases = ProcessInfo.processInfo.environment["SPIKE_PHASES"] ?? "ABCDE"
    let all: [(Character, (inout Report) async throws -> Void)] = [
      ("A", { try await measureCapture(frames, client, &$0) }),
      ("B", { try await measureContention(frames, client, &$0) }),
      ("C", { try await measureLatency(frames, client, &$0) }),
      ("D", { try await measureCPU(frames, device, &$0) }),
      ("E", { try await edgeCases(frames, client, lifecycle, device, &$0) }),
      (
        "F",
        {
          try await soakFlows(frames, client, lifecycle, device, app: build.artifact, &$0)
        }
      ),
      ("G", { try await soakStream(frames, client, device, &$0) }),
    ]
    for (phase, run) in all where phases.contains(phase) {
      do {
        if "ABCDE".contains(phase) { try await waitForHome(client) }
        try await run(&report)
        // Kept after every phase, so a run stopped early keeps what it measured.
        try? report.text.write(
          to: output.appending(path: "report.md"), atomically: true, encoding: .utf8)
      } catch {
        report.line("\n**Phase \(phase) stopped:** \(error)\n")
        narrate("✗ \(phase): \(error)")
        try? await lifecycle.launch(
          appID, on: device, arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"],
          environment: [:])
      }
    }
    await driver.stop()

    let file = output.appending(path: "report.md")
    try report.text.write(to: file, atomically: true, encoding: .utf8)
    print(report.text)
    narrate("▸ Report: \(file.path)")
  }

  // MARK: - A. Capture cost and frame rate, one request at a time

  static let configs: [FrameClient.Config] = [
    .init(mode: "main", scale: 1.0, quality: 0.6),
    .init(mode: "main", scale: 0.5, quality: 0.6),
    .init(mode: "main", scale: 0.33, quality: 0.5),
    .init(mode: "background", scale: 0.5, quality: 0.6),
    .init(mode: "background", scale: 0.33, quality: 0.5),
    .init(mode: "private", scale: 1.0, quality: 0.6),
    .init(mode: "private", scale: 1.0, quality: 0.3),
  ]

  static func measureCapture(_ frames: FrameClient, _ client: DriverClient, _ report: inout Report)
    async throws
  {
    narrate("▸ A. Capture cost")
    report.line("## A. Frames polled back to back (40 each, after 3 warm-up)\n")
    report.line(
      "| Mode (thread) | Scale | Quality | Size (px) | KB/frame | Round trip p50 / p90 (ms) | Capture p50 (ms) | Encode p50 (ms) | fps | MB/s |"
    )
    report.line("|---|---|---|---|---|---|---|---|---|---|")
    for config in configs {
      do {
        for _ in 0..<3 { _ = try await frames.frame(config) }
        var trips: [Int] = []
        var captures: [Int] = []
        var encodes: [Int] = []
        var bytes: [Int] = []
        var size = ""
        var thread = ""
        let clock = ContinuousClock()
        let start = clock.now
        for index in 0..<40 {
          let frame = try await frames.frame(config)
          trips.append(frame.roundTripMs)
          captures.append(frame.captureMs)
          encodes.append(frame.encodeMs)
          bytes.append(frame.jpeg.count)
          size = "\(frame.width)×\(frame.height)"
          thread = frame.thread
          if index == 0 {
            try frame.jpeg.write(to: output.appending(path: "frames/A-\(config.name).jpg"))
          }
        }
        let seconds = (clock.now - start).seconds
        let fps = Double(trips.count) / seconds
        let kb = Double(bytes.reduce(0, +)) / Double(bytes.count) / 1024
        report.line(
          "| \(config.mode) (\(thread)) | \(config.scale) | \(config.quality) | \(size) | \(kb.f(0)) | \(trips.p(50)) / \(trips.p(90)) | \(captures.p(50)) | \(encodes.p(50)) | \(fps.f(1)) | \((fps * kb / 1024).f(2)) |"
        )
      } catch {
        report.line("| \(config.mode) | \(config.scale) | \(config.quality) | failed: \(error) |")
      }
    }
    for (config, width) in [
      (FrameClient.Config(mode: "background", scale: 0.5, quality: 0.6), 2),
      (FrameClient.Config(mode: "background", scale: 0.5, quality: 0.6), 3),
      (FrameClient.Config(mode: "main", scale: 0.5, quality: 0.6), 2),
    ] {
      let poller = Poller(frames: frames, config: config, maxFPS: nil, width: width)
      poller.start()
      try await Task.sleep(for: .seconds(5))
      let summary = poller.stop()
      report.line(
        "| \(config.mode) ×\(width) in flight | \(config.scale) | \(config.quality) | | | | | | \((Double(summary.count) / summary.seconds).f(1)) | |"
      )
    }
    var pngTrips: [Int] = []
    let clock = ContinuousClock()
    for _ in 0..<15 {
      let start = clock.now
      _ = try await client.send(.screenshot)
      pngTrips.append((clock.now - start).ms)
    }
    report.line(
      "\nToday's `/v1/screenshot` (full PNG, base64 in JSON), for comparison: round trip p50 \(pngTrips.p(50)) ms, p90 \(pngTrips.p(90)) ms.\n"
    )
  }

  // MARK: - B. What a stream costs snapshot and act

  static func measureContention(
    _ frames: FrameClient, _ client: DriverClient, _ report: inout Report
  ) async throws {
    narrate("▸ B. Contention")
    report.line("## B. snapshot and act while frames stream\n")
    report.line(
      "12 cycles of: snapshot, tap \"Show details\", tap `details.close` (waits for the sheet), snapshot.\n"
    )
    report.line(
      "| Stream | Frames during | Stream fps | snapshot p50 / p90 (ms) | act p50 / p90 (ms) | Errors |"
    )
    report.line("|---|---|---|---|---|---|")
    let streams: [(String, FrameClient.Config?, Double?)] = [
      ("none", nil, nil),
      ("main 0.5×, unthrottled", .init(mode: "main", scale: 0.5, quality: 0.6), nil),
      ("main 0.5×, 10 fps cap", .init(mode: "main", scale: 0.5, quality: 0.6), 10),
      ("main 0.33×, 5 fps cap", .init(mode: "main", scale: 0.33, quality: 0.5), 5),
      ("background 0.5×, unthrottled", .init(mode: "background", scale: 0.5, quality: 0.6), nil),
      ("private q0.3, unthrottled", .init(mode: "private", scale: 1, quality: 0.3), nil),
    ]
    for (name, config, cap) in streams {
      let poller = config.map { Poller(frames: frames, config: $0, maxFPS: cap) }
      poller?.start()
      try await Task.sleep(for: .milliseconds(500))
      let result = await interactionCycles(client, count: 12)
      let streamed = poller?.stop()
      let fps = streamed.map { Double($0.count) / max($0.seconds, 0.001) }
      report.line(
        "| \(name) | \(streamed?.count ?? 0) | \(fps.map { $0.f(1) } ?? "–") | \(result.snapshots.p(50)) / \(result.snapshots.p(90)) | \(result.acts.p(50)) / \(result.acts.p(90)) | \(result.errors.isEmpty ? "0" : "\(result.errors.count): \(result.errors.first!)") |"
      )
      if !result.errors.isEmpty { try await recoverHome(client) }
    }
    report.line("")
  }

  struct Cycles {
    var snapshots: [Int] = []
    var acts: [Int] = []
    var errors: [String] = []
  }

  static func interactionCycles(_ client: DriverClient, count: Int) async -> Cycles {
    var cycles = Cycles()
    let clock = ContinuousClock()
    for _ in 0..<count {
      do {
        var start = clock.now
        _ = try await client.send(.snapshot, SnapshotPayload(appId: appID))
        cycles.snapshots.append((clock.now - start).ms)
        start = clock.now
        try await tap(client, .label("Show details").type(.button))
        cycles.acts.append((clock.now - start).ms)
        start = clock.now
        try await tap(client, .identifier("details.close"))
        cycles.acts.append((clock.now - start).ms)
        start = clock.now
        _ = try await client.send(.snapshot, SnapshotPayload(appId: appID))
        cycles.snapshots.append((clock.now - start).ms)
      } catch {
        cycles.errors.append("\(error)")
      }
    }
    return cycles
  }

  // MARK: - C. Tap to frame

  static func measureLatency(_ frames: FrameClient, _ client: DriverClient, _ report: inout Report)
    async throws
  {
    narrate("▸ C. Tap-to-frame latency")
    report.line("## C. From sending a tap to the first frame that shows its effect\n")
    report.line(
      "8 taps on \"Show details\" (the sheet slides up; animations off). A frame shows the effect when it differs from the last frame before the tap by more than the noise between still frames.\n"
    )
    report.line("| Stream | Tap → ack p50 (ms) | Tap → first changed frame p50 / max (ms) |")
    report.line("|---|---|---|")
    let streams: [(String, FrameClient.Config)] = [
      ("main 0.5×", .init(mode: "main", scale: 0.5, quality: 0.6)),
      ("background 0.5×", .init(mode: "background", scale: 0.5, quality: 0.6)),
      ("private q0.3", .init(mode: "private", scale: 1, quality: 0.3)),
    ]
    let clock = ContinuousClock()
    for (name, config) in streams {
      let poller = Poller(frames: frames, config: config, maxFPS: nil, keepImages: true)
      poller.start()
      var acks: [Int] = []
      var visible: [Int] = []
      for _ in 0..<8 {
        try await Task.sleep(for: .milliseconds(700))
        let before = poller.latest()
        let sent = clock.now
        try await tap(client, .label("Show details").type(.button))
        acks.append((clock.now - sent).ms)
        try await Task.sleep(for: .milliseconds(1200))
        if let before, let changed = poller.firstChanged(after: sent, comparedWith: before) {
          visible.append((changed - sent).ms)
        }
        try await tap(client, .identifier("details.close"))
      }
      _ = poller.stop()
      report.line(
        "| \(name) | \(acks.p(50)) | \(visible.isEmpty ? "none detected" : "\(visible.p(50)) / \(visible.max()!)") (\(visible.count)/8) |"
      )
    }
    report.line("")
  }

  // MARK: - D. Driver CPU

  static func measureCPU(_ frames: FrameClient, _ device: DeviceID, _ report: inout Report)
    async throws
  {
    narrate("▸ D. CPU")
    report.line("## D. CPU of the driver's runner process (`top`, 3 s each)\n")
    guard let pid = try await runnerPID(device) else {
      report.line("Runner process not found.\n")
      return
    }
    report.line("Runner pid \(pid).\n")
    report.line("| Stream | CPU % | fps |")
    report.line("|---|---|---|")
    let streams: [(String, FrameClient.Config?, Double?)] = [
      ("idle", nil, nil),
      ("main 0.5×, 10 fps cap", .init(mode: "main", scale: 0.5, quality: 0.6), 10),
      ("main 0.5×, unthrottled", .init(mode: "main", scale: 0.5, quality: 0.6), nil),
      ("background 0.5×, unthrottled", .init(mode: "background", scale: 0.5, quality: 0.6), nil),
      ("private q0.3, unthrottled", .init(mode: "private", scale: 1, quality: 0.3), nil),
    ]
    for (name, config, cap) in streams {
      let poller = config.map { Poller(frames: frames, config: $0, maxFPS: cap) }
      poller?.start()
      try await Task.sleep(for: .milliseconds(500))
      let cpu = try await cpuPercent(pid)
      let streamed = poller?.stop()
      let fps = streamed.map { Double($0.count) / max($0.seconds, 0.001) }
      report.line("| \(name) | \(cpu) | \(fps.map { $0.f(1) } ?? "–") |")
    }
    report.line("")
  }

  /// The runner on this simulator: other sessions run drivers on theirs.
  static func runnerPID(_ device: DeviceID) async throws -> Int32? {
    let output = try await ProcessRunner().run(
      ProcessCommand(
        URL(filePath: "/usr/bin/pgrep"), ["-f", "\(device.rawValue).*CrampetDriverUITests-Runner"]),
      timeout: .seconds(20), check: false)
    return output.stdoutText.split(separator: "\n").first.flatMap { Int32($0) }
  }

  static func cpuPercent(_ pid: Int32) async throws -> String {
    let output = try await ProcessRunner().run(
      ProcessCommand(
        URL(filePath: "/usr/bin/top"), ["-l", "4", "-s", "1", "-pid", "\(pid)", "-stats", "cpu"]),
      timeout: .seconds(20), check: false)
    // The first sample has no delta; average the others.
    let values = output.stdoutText.split(separator: "\n")
      .compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }.dropFirst()
    guard !values.isEmpty else { return "?" }
    return (values.reduce(0, +) / Double(values.count)).f(0)
  }

  // MARK: - E. Edge cases

  static func edgeCases(
    _ frames: FrameClient, _ client: DriverClient, _ lifecycle: SimctlLifecycle, _ device: DeviceID,
    _ report: inout Report
  ) async throws {
    narrate("▸ E. Edge cases")
    report.line("## E. What the stream shows (frames in `.build/spike-06/frames/E-*.jpg`)\n")
    let config = FrameClient.Config(mode: "main", scale: 0.5, quality: 0.6)
    let save = { (name: String) async throws -> String in
      let frame = try await frames.frame(config)
      try frame.jpeg.write(to: output.appending(path: "frames/E-\(name).jpg"))
      return "\(frame.width)×\(frame.height), \(frame.captureMs) ms"
    }
    report.line("- Sheet shown: \(try await showSheet(client, save))")

    // The keyboard, from the welcome screen.
    try await lifecycle.launch(
      appID, on: device, arguments: ["-crampetTestMode", "-crampetDisableAnimations"],
      environment: [:])
    try await waitForForeground(client)
    try await tap(client, .identifier("welcome.signIn"), timeoutMs: 10_000)
    try await tap(client, .identifier("signIn.email"))
    try await Task.sleep(for: .milliseconds(800))
    report.line("- Keyboard up: \(try await save("keyboard"))")

    // App not running: the stream shows SpringBoard.
    try await lifecycle.terminate(appID, on: device)
    try await Task.sleep(for: .milliseconds(800))
    report.line("- App terminated (home screen): \(try await save("springboard"))")

    // Frames during a relaunch, polled as fast as they come.
    let poller = Poller(frames: frames, config: config, maxFPS: nil)
    poller.start()
    try await lifecycle.launch(
      appID, on: device, arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"],
      environment: [:])
    try await Task.sleep(for: .seconds(3))
    let relaunch = poller.stop()
    report.line(
      "- During a relaunch (3 s): \(relaunch.count) frames, \(relaunch.errors) failed requests"
    )

    // A client that goes away mid-request: the next request still answers.
    let task = Task { try await frames.frame(config) }
    try await Task.sleep(for: .milliseconds(20))
    task.cancel()
    _ = try? await task.value
    let after = try await frames.frame(config)
    report.line(
      "- A request cancelled mid-flight, then another: the next answered in \(after.roundTripMs) ms\n"
    )
  }

  static func showSheet(_ client: DriverClient, _ save: (String) async throws -> String)
    async throws -> String
  {
    try await tap(client, .label("Show details").type(.button))
    try await Task.sleep(for: .milliseconds(500))
    let result = try await save("sheet")
    try await tap(client, .identifier("details.close"))
    return result
  }

  // MARK: - Helpers

  static func tap(_ client: DriverClient, _ query: ElementQuery, timeoutMs: Int = 5000)
    async throws
  {
    _ = try await client.send(
      .act,
      ActPayload(
        appId: appID, target: .element(query: query, expectedFrame: nil), action: .tap,
        timeoutMs: timeoutMs))
  }

  static func waitForForeground(_ client: DriverClient) async throws {
    let deadline = ContinuousClock.now + .seconds(20)
    while ContinuousClock.now < deadline {
      if try await client.send(.appState, AppPayload(appId: appID)).state == .foreground { return }
      try await Task.sleep(for: .milliseconds(200))
    }
    throw SpikeError("The app didn't come to the foreground")
  }

  static func waitForHome(_ client: DriverClient) async throws {
    let deadline = ContinuousClock.now + .seconds(20)
    while ContinuousClock.now < deadline {
      let snapshot = try await client.send(.snapshot, SnapshotPayload(appId: appID))
      if snapshot.app.contains(identifier: "home.greeting") { return }
      try await Task.sleep(for: .milliseconds(300))
    }
    throw SpikeError("Home didn't show")
  }

  /// After a failed cycle the sheet may still be up.
  static func recoverHome(_ client: DriverClient) async throws {
    try? await tap(client, .identifier("details.close"), timeoutMs: 1000)
    try await waitForHome(client)
  }

  static func narrate(_ message: String) {
    FileHandle.standardError.write(Data("\(message)\n".utf8))
  }
}

// MARK: - Frames

struct FrameClient: Sendable {
  struct Config: Sendable {
    let mode: String
    let scale: Double
    let quality: Double
    var name: String { "\(mode)-\(scale)-\(quality)" }
  }

  struct Frame: Sendable {
    let jpeg: Data
    let captureMs: Int
    let encodeMs: Int
    let roundTripMs: Int
    let width: Int
    let height: Int
    let thread: String
  }

  let baseURL: URL

  private static let session: URLSession = {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.connectionProxyDictionary = [:]
    configuration.httpMaximumConnectionsPerHost = 4
    return URLSession(configuration: configuration)
  }()

  func frame(_ config: Config) async throws -> Frame {
    var request = URLRequest(url: baseURL.appending(path: "/v1/spike/frame"))
    request.httpMethod = "POST"
    request.timeoutInterval = 10
    request.setValue(config.mode, forHTTPHeaderField: "x-mode")
    request.setValue(String(config.scale), forHTTPHeaderField: "x-scale")
    request.setValue(String(config.quality), forHTTPHeaderField: "x-quality")
    let clock = ContinuousClock()
    let start = clock.now
    let (data, response) = try await Self.session.data(for: request)
    let elapsed = (clock.now - start).ms
    guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
      let error = (response as? HTTPURLResponse)?.value(forHTTPHeaderField: "x-error") ?? "?"
      throw SpikeError(
        "frame \(config.name): HTTP \((response as? HTTPURLResponse)?.statusCode ?? 0) \(error)")
    }
    let header = { (name: String) in Int(http.value(forHTTPHeaderField: name) ?? "") ?? -1 }
    return Frame(
      jpeg: data, captureMs: header("x-capture-ms"), encodeMs: header("x-encode-ms"),
      roundTripMs: elapsed, width: header("x-width"), height: header("x-height"),
      thread: http.value(forHTTPHeaderField: "x-thread") ?? "?")
  }
}

/// Polls frames in the background, as a mirror would, and remembers when each arrived.
final class Poller: Sendable {
  struct Summary {
    let count: Int
    let errors: Int
    let seconds: Double
  }

  private struct State {
    var arrivals: [(at: ContinuousClock.Instant, sample: [UInt8]?)] = []
    var errors = 0
    var task: Task<Void, Never>?
    var started = ContinuousClock.now
  }

  let frames: FrameClient
  let config: FrameClient.Config
  let maxFPS: Double?
  let keepImages: Bool
  private let state = Mutex(State())

  let width: Int

  init(
    frames: FrameClient, config: FrameClient.Config, maxFPS: Double?, keepImages: Bool = false,
    width: Int = 1
  ) {
    self.width = width
    self.frames = frames
    self.config = config
    self.maxFPS = maxFPS
    self.keepImages = keepImages
  }

  func start() {
    // Polls alongside the measured calls, on purpose outliving each of them.
    let task = Task { [self] in
      await withTaskGroup { group in
        for _ in 0..<width { group.addTask { await self.poll() } }
      }
    }
    state.withLock {
      $0.task = task
      $0.started = .now
    }
  }

  private func poll() async {
    do {
      let interval = maxFPS.map { Duration.milliseconds(Int(1000 / $0)) }
      while !Task.isCancelled {
        let started = ContinuousClock.now
        do {
          let frame = try await frames.frame(config)
          let sample = keepImages ? Thumbnail.gray(frame.jpeg) : nil
          state.withLock { $0.arrivals.append((ContinuousClock.now, sample)) }
        } catch {
          state.withLock { $0.errors += 1 }
        }
        if let interval {
          let next = started + interval
          if next > ContinuousClock.now { try? await Task.sleep(until: next) }
        }
      }
    }
  }

  func stop() -> Summary {
    let (task, summary) = state.withLock { state in
      (
        state.task,
        Summary(
          count: state.arrivals.count, errors: state.errors,
          seconds: (ContinuousClock.now - state.started).seconds)
      )
    }
    task?.cancel()
    return summary
  }

  func latest() -> [UInt8]? {
    state.withLock { $0.arrivals.last?.sample }
  }

  /// The arrival of the first frame after `instant` that differs from `before` by more than the
  /// noise between the frames that came just before it.
  func firstChanged(after instant: ContinuousClock.Instant, comparedWith before: [UInt8])
    -> ContinuousClock.Instant?
  {
    state.withLock { state in
      let samples = state.arrivals.compactMap { arrival in arrival.sample.map { (arrival.at, $0) } }
      let earlier = samples.filter { $0.0 < instant }.suffix(4).map(\.1)
      let noise = zip(earlier, earlier.dropFirst()).map { Thumbnail.difference($0, $1) }.max() ?? 0
      return samples.first { $0.0 > instant && Thumbnail.difference($0.1, before) > noise + 2 }?.0
    }
  }
}

enum Thumbnail {
  /// A 24×52 grayscale thumbnail, enough to tell a sheet from no sheet.
  static func gray(_ jpeg: Data) -> [UInt8]? {
    guard let source = CGImageSourceCreateWithData(jpeg as CFData, nil),
      let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
    else { return nil }
    let (width, height) = (24, 52)
    var pixels = [UInt8](repeating: 0, count: width * height)
    let drawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
      guard
        let context = CGContext(
          data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
          bytesPerRow: width, space: CGColorSpaceCreateDeviceGray(),
          bitmapInfo: CGImageAlphaInfo.none.rawValue)
      else { return false }
      context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
      return true
    }
    return drawn ? pixels : nil
  }

  /// Mean absolute difference, 0…255.
  static func difference(_ a: [UInt8], _ b: [UInt8]) -> Double {
    guard a.count == b.count, !a.isEmpty else { return 255 }
    return Double(zip(a, b).reduce(0) { $0 + abs(Int($1.0) - Int($1.1)) }) / Double(a.count)
  }
}

// MARK: - Report and small helpers

struct Report {
  private(set) var text = ""
  mutating func line(_ line: String) { text += line + "\n" }
}

struct SpikeError: Error, CustomStringConvertible {
  let description: String
  init(_ description: String) { self.description = description }
}

extension RawSnapshot.Node {
  func contains(identifier: String) -> Bool {
    self.identifier == identifier || children.contains { $0.contains(identifier: identifier) }
  }
}

extension [Int] {
  func p(_ percentile: Int) -> Int {
    guard !isEmpty else { return -1 }
    let sorted = self.sorted()
    return sorted[Swift.min(sorted.count - 1, sorted.count * percentile / 100)]
  }
}

extension Double {
  func f(_ digits: Int) -> String { formatted(.number.precision(.fractionLength(digits))) }
}

extension Duration {
  var ms: Int { Int(seconds * 1000) }
  var seconds: Double {
    Double(components.seconds) + Double(components.attoseconds) / 1e18
  }
}
