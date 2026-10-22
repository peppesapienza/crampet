import CrampetDevice
import CrampetDriver
import CrampetExecution
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

/// `/v1/screen/frame` on a simulator: a stream polled at ~7 fps while the fixture's flows run, the
/// main-actor fallback, and (when asked) the runner's memory over a long stream.
///
///     CRAMPET_E2E=1 swift test --package-path packages/core --filter ScreenFramesE2ETests
///     CRAMPET_E2E=1 CRAMPET_E2E_FRAME_SOAK_MINUTES=5 swift test --package-path packages/core --filter runnerMemory
extension E2E {
  @Suite
  struct ScreenFramesE2ETests {
    static let soakMinutes = ProcessInfo.processInfo.environment[
      "CRAMPET_E2E_FRAME_SOAK_MINUTES"
    ].flatMap(Int.init)

    /// Off the main thread, frames cost the deterministic path nothing: every flow stays green.
    @Test(.timeLimit(.minutes(60)))
    func framesStreamWhileTheFixtureFlowsRun() async throws {
      let library = try await FlowFiles(directory: FixtureFlowsE2ETests.flows).library()
      let flows = try library.selecting(ids: [], environment: nil).flows
      let processes = ProcessRunner()
      let lifecycle = SimctlLifecycle(runner: processes)
      let device = try await lifecycle.boot(E2E.device).id
      let product = try await E2E.driverBuild(runner: processes).build()
      let app = try await E2E.fixtureApp(runner: processes)
      try await lifecycle.install(app, on: device)
      let process = E2E.driverProcess(
        product, device: device, log: "driver-screen-frames.log", runner: processes)
      let client = try await process.start()
      defer { await process.stop() }
      #expect(try await client.send(.health).supportedCommands.contains(ScreenFrameCommand.path))

      let runner = Runner(
        app: AppUnderTest(appID: E2E.appID, build: app), device: device,
        lifecycle: lifecycle, flows: library)
      let driver = XCUITestUIDriver(client: client)
      let (passed, stream) = try await client.streaming(FramePayload(), every: .milliseconds(140)) {
        var passed = 0
        for flow in flows {
          let session = DeviceSession(appID: E2E.appID, driver: driver)
          let result = try await runner.run(
            flow, on: session, variables: FixtureFlowsE2ETests.variables)
          print("▸ \(flow.id): \(result.status.rawValue) in \(result.duration)")
          if let divergence = result.divergence {
            print("  ✗ \(divergence.path): \(divergence.error)")
          }
          #expect(result.status == .passed, "\(flow.id) didn't pass")
          if result.status == .passed { passed += 1 }
        }
        return passed
      }
      print("▸ \(passed)/\(flows.count) flows passed; stream: \(stream)")

      #expect(stream.failures.isEmpty, "\(stream.failures)")
      #expect(stream.fps >= 5, "a host polls at ~7 fps")
      #expect(stream.captures == [.offMain])
      #expect(stream.allJPEG)
      let size = try #require(stream.sizes.first)
      #expect(stream.sizes.count == 1 && size.width < size.height, "one portrait size")
    }

    /// `ScreenFrames` over the real driver: two requests in flight, JPEGs in capture order, near the
    /// ~10 fps the capture allows.
    @Test(.timeLimit(.minutes(10)))
    func screenFramesArriveInOrderAtTheRequestedRate() async throws {
      try await E2E.withFixture(arguments: Self.signedIn) { client, _ in
        let frames = try ScreenFrames(of: XCUITestUIDriver(client: client), rate: 10, scale: 0.5)
        let clock = ContinuousClock()
        var received: [DeviceFrame] = []
        var start: ContinuousClock.Instant?
        for try await frame in frames {
          start = start ?? clock.now
          received.append(frame)
          if received.count == 30 { break }
        }
        let seconds = try #require(start.map { (clock.now - $0) / .seconds(1) })
        let fps = Double(received.count - 1) / seconds
        print("▸ \(received.count) frames, \(String(format: "%.1f", fps)) fps")

        #expect(received.count == 30)
        #expect(fps >= 5 && fps <= 10.5, "\(fps) fps at a requested 10")
        #expect(received.allSatisfy { $0.jpeg.starts(with: [0xFF, 0xD8]) })
        #expect(Set(received.map(\.size)).count == 1)
        let size = try #require(received.first?.size)
        #expect(size.width < size.height)
        #expect(zip(received, received.dropFirst()).allSatisfy { $0.capturedAt < $1.capturedAt })
      }
    }

    /// The fallback captures on the main actor: never more than 2 fps, and never while a command
    /// runs, but still between back-to-back commands.
    @Test(.timeLimit(.minutes(30)))
    func mainActorFallbackCapturesOnlyBetweenCommands() async throws {
      try await E2E.withFixture(arguments: Self.signedIn) { client, _ in
        let fallback = FramePayload(scale: 0.33, quality: 0.5, capture: .mainActor)
        let deadline = ContinuousClock.now + .seconds(3)
        let idle = await client.stream(fallback, every: nil) { ContinuousClock.now < deadline }
        print("▸ idle fallback: \(idle)")
        #expect(idle.failures.isEmpty, "\(idle.failures)")
        #expect(idle.captures == [.mainActor])
        #expect(idle.fps <= 2.2)
        // `capturedAt` travels in whole milliseconds.
        #expect(idle.intervals.allSatisfy { $0 >= 0.49 }, "\(idle.intervals)")

        let (acts, stream) = try await client.streaming(fallback) {
          var acts: [ClosedRange<Date>] = []
          for _ in 0..<4 {
            for query in [
              CrampetDriver.ElementQuery.label("Show details").type(.button),
              .identifier("details.close"),
            ] {
              let start = Date()
              try await client.act(.tap, on: query)
              acts.append(start...Date())
            }
          }
          return acts
        }
        print("▸ fallback during acts: \(stream)")
        #expect(stream.failures.isEmpty, "\(stream.failures)")
        #expect(stream.count > 0, "frames still come between commands")
        // The host's view of an act is a little wider than the driver's: allow 50 ms each side.
        let during = stream.capturedAt.filter { at in
          acts.contains {
            at > $0.lowerBound.addingTimeInterval(0.05)
              && at < $0.upperBound.addingTimeInterval(-0.05)
          }
        }
        #expect(during.isEmpty, "captured while an act ran: \(during)")
      }
    }

    /// The runner's RSS over an off-main stream as fast as it comes: flat, after warm-up.
    @Test(.enabled(if: soakMinutes != nil), .timeLimit(.minutes(120)))
    func runnerMemoryStaysFlatOverALongStream() async throws {
      let minutes = try #require(Self.soakMinutes)
      try await E2E.withFixture(arguments: Self.signedIn) { client, device in
        let pid = try #require(try await Self.runnerPID(on: device), "no runner process")
        let (samples, stream) = try await client.streaming(FramePayload()) {
          let start = ContinuousClock.now
          var samples: [(seconds: Int, rssMB: Double)] = []
          while ContinuousClock.now < start + .seconds(minutes * 60) {
            if let rss = try await Self.residentMB(of: pid) {
              let seconds = Int((ContinuousClock.now - start) / .seconds(1))
              samples.append((seconds, rss))
              print("▸ \(seconds) s: runner RSS \(String(format: "%.1f", rss)) MB")
            }
            try await Task.sleep(for: .seconds(30))
          }
          return samples
        }
        print("▸ \(minutes) min stream: \(stream)")
        print("▸ RSS samples (s, MB): \(samples.map { "\($0.seconds): \($0.rssMB)" })")

        #expect(stream.failures.isEmpty, "\(stream.failures)")
        let warm = try #require(samples.first { $0.seconds >= 60 } ?? samples.last)
        let last = try #require(samples.last)
        #expect(last.rssMB - warm.rssMB < 20, "the runner's memory grew")
      }
    }

    // MARK: - Helpers

    static let signedIn = ["-crampetSkipLogin", "-crampetDisableAnimations"]

    /// The CrampetDriver runner on `device`: the simulator's processes run on the Mac, with the
    /// device's UDID in their path.
    static func runnerPID(on device: DeviceID) async throws -> Int32? {
      let output = try await ProcessRunner().run(
        ProcessCommand(
          URL(filePath: "/usr/bin/pgrep"),
          ["-f", "\(device.rawValue).*CrampetDriverUITests-Runner"]),
        timeout: .seconds(20), check: false)
      return output.stdoutText.split(separator: "\n").first.flatMap { Int32($0) }
    }

    static func residentMB(of pid: Int32) async throws -> Double? {
      let output = try await ProcessRunner().run(
        ProcessCommand(URL(filePath: "/bin/ps"), ["-o", "rss=", "-p", "\(pid)"]),
        timeout: .seconds(20), check: false)
      return Double(output.stdoutText.trimmingCharacters(in: .whitespacesAndNewlines))
        .map { $0 / 1024 }
    }
  }
}

/// Tells a stream when to stop.
private final class Flag: Sendable {
  private let value = Mutex(false)

  var isSet: Bool { value.withLock { $0 } }

  func set() { value.withLock { $0 = true } }
}

/// What a host saw of a frame stream.
private struct StreamedFrames: CustomStringConvertible {
  var failures: [String] = []
  var captures: Set<FramePayload.Capture> = []
  var sizes: Set<Size> = []
  var allJPEG = true
  var capturedAt: [Date] = []
  var captureMs: [Int] = []
  var bytes = 0
  var duration = Duration.zero

  var count: Int { capturedAt.count }

  var fps: Double {
    Double(count) / max(duration / .seconds(1), 0.001)
  }

  /// Seconds between consecutive captures.
  var intervals: [Double] {
    zip(capturedAt, capturedAt.dropFirst()).map { $1.timeIntervalSince($0) }
  }

  mutating func add(_ frame: ScreenFrame) {
    captures.insert(frame.capture)
    sizes.insert(Size(width: Double(frame.width), height: Double(frame.height)))
    allJPEG = allJPEG && frame.jpeg.starts(with: [0xFF, 0xD8])
    capturedAt.append(frame.capturedAt)
    captureMs.append(frame.captureMs)
    bytes += frame.jpeg.count
  }

  var description: String {
    let capture = captureMs.sorted()
    let p50 = capture.isEmpty ? 0 : capture[capture.count / 2]
    return """
      \(count) frames in \(duration) (\(String(format: "%.1f", fps)) fps), \
      \(count == 0 ? 0 : bytes / count / 1024) KB each, capture p50 \(p50) ms, \
      \(failures.count) failed, sizes \(sizes.map { "\(Int($0.width))×\(Int($0.height))" })
      """
  }
}

extension DriverClient {
  /// Streams frames while `work` runs; the stream stops when it returns or throws.
  fileprivate func streaming<T>(
    _ payload: FramePayload, every period: Duration? = nil, during work: () async throws -> T
  ) async throws -> (T, StreamedFrames) {
    let done = Flag()
    async let streamed = stream(payload, every: period) { !done.isSet }
    let value = try await work()
    done.set()
    return (value, await streamed)
  }

  /// Polls frames, one request in flight, starting one every `period` (or as fast as they come)
  /// while `running` holds.
  fileprivate func stream(
    _ payload: FramePayload, every period: Duration?, while running: @Sendable () -> Bool
  ) async -> StreamedFrames {
    var streamed = StreamedFrames()
    let clock = ContinuousClock()
    let start = clock.now
    while running(), !Task.isCancelled {
      let begin = clock.now
      do {
        streamed.add(try await send(.screenFrame, payload, timeout: .seconds(10)))
      } catch is CancellationError {
        break
      } catch {
        let seconds = Int((clock.now - start) / .seconds(1))
        streamed.failures.append("at \(seconds) s: \(error)")
      }
      if let period { try? await Task.sleep(until: begin + period, clock: clock) }
    }
    streamed.duration = clock.now - start
    return streamed
  }
}
