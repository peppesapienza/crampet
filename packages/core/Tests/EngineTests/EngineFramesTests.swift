import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetEngine

/// `Engine.screenFrames`: a running session's device as frames, on a fake platform whose driver
/// hangs on a snapshot, so the run lasts until the test cancels it.
struct EngineFramesTests {
  @Test(.timeLimit(.minutes(1)))
  func framesFollowTheRunAndEndWithIt() async throws {
    let driver = MirroringDriver()
    let (engine, _, project) = try await EngineRunTests.setUp(ui: driver)
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))

    let frames = try await engine.screenFrames(of: handle.session, rate: 50, scale: 0.25)
    var received: [DeviceFrame] = []
    for try await frame in frames {
      received.append(frame)
      if received.count == 3 { break }
    }
    #expect(received.count == 3)
    #expect(driver.scales.allSatisfy { $0 == 0.25 })

    // The session ends: its driver stops, which the fake shows by refusing connections.
    let following = Task { try await frames.reduce(0) { count, _ in count + 1 } }
    await engine.cancel(handle.session)
    driver.stop()
    _ = try await following.value
  }

  @Test(.timeLimit(.minutes(1)))
  func nothingIsCapturedUntilTheFramesAreIterated() async throws {
    let driver = MirroringDriver()
    let (engine, _, project) = try await EngineRunTests.setUp(ui: driver)
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))

    let frames = try await engine.screenFrames(of: handle.session, rate: 50)
    for try await entry in await engine.events(handle.session) {
      if case .runStepStarted = entry.event { break }
    }
    try await Task.sleep(for: .milliseconds(100))
    #expect(driver.scales.isEmpty)

    for try await _ in frames { break }
    #expect(!driver.scales.isEmpty)
    await engine.cancel(handle.session)
  }

  @Test(.timeLimit(.minutes(1)))
  func framesWaitForTheDeviceToComeUp() async throws {
    let driver = MirroringDriver()
    let (engine, platform, project) = try await EngineRunTests.setUp(ui: driver, gated: true)
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))

    let first = Task<DeviceFrame?, any Error> {
      for try await frame in try await engine.screenFrames(of: handle.session, rate: 50) {
        return frame
      }
      return nil
    }
    try await Task.sleep(for: .milliseconds(300))
    #expect(driver.scales.isEmpty, "the build hasn't finished")
    platform.builds.release()

    #expect(try await first.value != nil)
    await engine.cancel(handle.session)
  }

  @Test func aSessionThatEndedWithoutADeviceHasNoFrames() async throws {
    let failure = CrampetError(code: .buildFailed, message: "App didn't build")
    let (engine, _, project) = try await EngineRunTests.setUp(buildFailure: failure)
    let handle = try await engine.startRun(project, RunRequest(device: FakeLifecycle.id))
    _ = try await EngineRunTests.collect(engine.events(handle.session))

    var count = 0
    for try await _ in try await engine.screenFrames(of: handle.session) { count += 1 }

    #expect(count == 0)
  }

  @Test func aSessionThisEngineDidntStartHasNoFrames() async throws {
    let engine = try TestProjects.engine()

    let error = await #expect(throws: CrampetError.self) {
      try await engine.screenFrames(of: SessionID())
    }

    #expect(error?.code == .invalidArguments)
  }

  @Test(arguments: [(0.0, 0.5), (8, 0), (8, 2)])
  func framesRefuseARateOrScaleOutOfRange(rate: Double, scale: Double) async throws {
    let (engine, _, project) = try await EngineRunTests.setUp()
    let handle = try await engine.startRun(
      project, RunRequest(flows: ["b.next"], device: FakeLifecycle.id))
    _ = try await EngineRunTests.collect(engine.events(handle.session))

    let error = await #expect(throws: CrampetError.self) {
      try await engine.screenFrames(of: handle.session, rate: rate, scale: scale)
    }

    #expect(error?.code == .invalidArguments)
  }
}

/// A driver that shows frames at once and never shows a screen, so a step waits until the run is
/// cancelled; once `stop`ped, it refuses connections like a driver that has exited.
private final class MirroringDriver: ScreenOnlyDriver {
  private struct State {
    var scales: [Double] = []
    var stopped = false
  }

  private let state = Mutex(State())

  var scales: [Double] { state.withLock(\.scales) }

  func stop() { state.withLock { $0.stopped = true } }

  func snapshot(of appID: String, generation: Int) async throws -> Snapshot {
    try await Task.sleep(for: .seconds(3600))
    throw CancellationError()
  }

  func act(
    _ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration
  ) async throws -> ActionOutcome {
    throw CancellationError()
  }

  func hideKeyboard(in appID: String) async throws {}

  func screenFrame(scale: Double) async throws -> DeviceFrame {
    let stopped = state.withLock { state in
      state.scales.append(scale)
      return state.stopped
    }
    guard !stopped else {
      throw CrampetError(code: .driverUnavailable, message: "Can't reach the driver")
    }
    try await Task.sleep(for: .milliseconds(2))
    return DeviceFrame(
      jpeg: Data([0xFF, 0xD8]), size: Size(width: 98, height: 213), capturedAt: .now)
  }
}
