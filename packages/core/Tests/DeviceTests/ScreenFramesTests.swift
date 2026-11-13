import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

/// `ScreenFrames` against a driver whose captures take as long as a test says and fail when it says.
struct ScreenFramesTests {
  @Test func startsARequestEveryPeriodAtMost() async throws {
    let driver = FrameDriver(capture: .milliseconds(5))
    let frames = try ScreenFrames(of: driver, rate: 20)
    let clock = ContinuousClock()
    let begin = clock.now

    let taken = try await frames.take(10)

    #expect(taken.count == 10)
    // The nth request can't start before n periods, whichever poller sends it.
    let starts = driver.starts.sorted()
    #expect(starts.count >= 10)
    for (n, start) in starts.prefix(10).enumerated() {
      #expect(start - begin >= .milliseconds(50) * n)
    }
  }

  @Test func keepsTwoRequestsInFlight() async throws {
    // A capture takes three periods: a third request must wait for one of the two.
    let driver = FrameDriver(capture: .milliseconds(150))
    let frames = try ScreenFrames(of: driver, rate: 20)

    _ = try await frames.take(6)

    #expect(driver.maxInFlight == 2)
  }

  @Test func aFailedFrameIsSkipped() async throws {
    let driver = FrameDriver(capture: .milliseconds(2)) { call in
      switch call {
      case 1: CrampetError(code: .timeout, message: "The driver didn't answer")
      case 2: CrampetError(code: .xctestException, message: "No screenshot")
      default: nil
      }
    }
    let frames = try ScreenFrames(of: driver, rate: 50)

    let taken = try await frames.take(4)

    #expect(taken.map(\.jpeg.last) == [0, 3, 4, 5])
  }

  @Test func aFrameCapturedBeforeOneAlreadySeenIsDropped() async throws {
    // Call 0 is the slow one: call 1 is captured later and arrives first.
    let driver = FrameDriver(capture: .milliseconds(2)) { _ in
      nil
    } delay: { call in
      call == 0 ? .milliseconds(80) : .milliseconds(2)
    }
    let frames = try ScreenFrames(of: driver, rate: 50)

    let taken = try await frames.take(4)

    #expect(taken.map(\.jpeg.last) == [1, 2, 3, 4])
  }

  @Test func stopsPollingWhenTheConsumerStopsIterating() async throws {
    let driver = FrameDriver(capture: .milliseconds(5))
    let frames = try ScreenFrames(of: driver, rate: 100)

    _ = try await frames.take(3)

    try await expectPollingStopped(driver)
  }

  @Test func endsWhenTheConsumingTaskIsCancelled() async throws {
    let driver = FrameDriver(capture: .milliseconds(5))
    let frames = try ScreenFrames(of: driver, rate: 100)
    let received = Mutex(0)

    let consumer = Task {
      for try await _ in frames { received.withLock { $0 += 1 } }
    }
    while received.withLock({ $0 }) < 2 { try await Task.sleep(for: .milliseconds(5)) }
    consumer.cancel()
    try await consumer.value  // ends without throwing

    try await expectPollingStopped(driver)
  }

  @Test func endsWhenTheDriverIsGone() async throws {
    let gone = CrampetError(code: .driverUnavailable, message: "Can't reach the driver")
    // Frames come, then the driver stops answering.
    let driver = FrameDriver(capture: .milliseconds(2)) { $0 >= 3 ? gone : nil }
    let frames = try ScreenFrames(of: driver, rate: 50)

    var received: [DeviceFrame] = []
    let error = await #expect(throws: CrampetError.self) {
      for try await frame in frames { received.append(frame) }
    }

    #expect(received.count == 3)
    #expect(error == gone)
  }

  @Test func oneUnreachableRequestIsSkipped() async throws {
    let driver = FrameDriver(capture: .milliseconds(2)) { call in
      call == 1 ? CrampetError(code: .driverUnavailable, message: "Can't reach the driver") : nil
    }
    let frames = try ScreenFrames(of: driver, rate: 100)

    #expect(try await frames.take(4).count == 4)
  }

  @Test func endsAtOnceWhenThereIsNoDevice() async throws {
    let frames = try ScreenFrames { nil }

    #expect(try await frames.take(1).isEmpty)
  }

  @Test func waitsForTheDeviceToCome() async throws {
    let driver = FrameDriver(capture: .zero)
    let arrived = Mutex(false)
    let frames = try ScreenFrames(rate: 100) {
      while !arrived.withLock({ $0 }) { try await Task.sleep(for: .milliseconds(5)) }
      return driver
    }

    let taking = Task { try await frames.take(2) }
    try await Task.sleep(for: .milliseconds(50))
    #expect(driver.starts.isEmpty)
    arrived.withLock { $0 = true }

    #expect(try await taking.value.count == 2)
  }

  @Test func aDriverGoneOnPurposeEndsTheStreamWithoutAnError() async throws {
    let gone = CrampetError(code: .driverUnavailable, message: "Can't reach the driver")
    let driver = FrameDriver(capture: .milliseconds(2)) { $0 >= 3 ? gone : nil }
    // The device is asked for again once the driver is gone, and says it has stopped.
    let asked = Mutex(0)
    let frames = try ScreenFrames(rate: 50) {
      asked.withLock { asked in
        asked += 1
        return asked == 1 ? driver : nil
      }
    }

    var received = 0
    for try await _ in frames { received += 1 }

    #expect(received == 3)
  }

  @Test(arguments: [(0.0, 0.5), (-1, 0.5), (.infinity, 0.5), (8, 0), (8, 1.5)])
  func refusesARateOrScaleOutOfRange(rate: Double, scale: Double) {
    let error = #expect(throws: CrampetError.self) {
      try ScreenFrames(of: FrameDriver(capture: .zero), rate: rate, scale: scale)
    }
    #expect(error?.code == .invalidArguments)
  }

  @Test func asksTheDriverForTheScale() async throws {
    let driver = FrameDriver(capture: .zero)

    _ = try await ScreenFrames(of: driver, rate: 100, scale: 0.25).take(1)

    #expect(driver.scales.first == 0.25)
  }
}

/// Polling has stopped: no request starts later, and none is still running.
private func expectPollingStopped(_ driver: FrameDriver) async throws {
  try await Task.sleep(for: .milliseconds(100))
  let settled = driver.starts.count
  try await Task.sleep(for: .milliseconds(150))
  #expect(driver.starts.count == settled)
  #expect(driver.inFlight == 0)
}

/// Frame `n` (counting requests from 0) is captured `n` seconds after 1000, and holds `n` in its
/// last byte.
private final class FrameDriver: ScreenOnlyDriver {
  private struct State {
    var starts: [ContinuousClock.Instant] = []
    var scales: [Double] = []
    var inFlight = 0
    var maxInFlight = 0
  }

  private let state = Mutex(State())
  private let delay: @Sendable (Int) -> Duration
  private let failure: @Sendable (Int) -> CrampetError?

  /// Every capture takes `capture`, or `delay(call)` when given; `failing` fails requests.
  init(
    capture: Duration, failing failure: @escaping @Sendable (Int) -> CrampetError? = { _ in nil },
    delay: (@Sendable (Int) -> Duration)? = nil
  ) {
    self.failure = failure
    self.delay = delay ?? { _ in capture }
  }

  var starts: [ContinuousClock.Instant] { state.withLock(\.starts) }
  var scales: [Double] { state.withLock(\.scales) }
  var inFlight: Int { state.withLock(\.inFlight) }
  var maxInFlight: Int { state.withLock(\.maxInFlight) }

  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot
  {
    throw CrampetError(code: .unsupported, message: "Frames only")
  }

  func act(
    _ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration
  ) async throws -> ActionOutcome {
    throw CrampetError(code: .unsupported, message: "Frames only")
  }

  func hideKeyboard(in appID: String) async throws {}

  func screenFrame(scale: Double) async throws -> DeviceFrame {
    let call = state.withLock { state in
      state.starts.append(.now)
      state.scales.append(scale)
      state.inFlight += 1
      state.maxInFlight = max(state.maxInFlight, state.inFlight)
      return state.starts.count - 1
    }
    defer { state.withLock { $0.inFlight -= 1 } }
    try await Task.sleep(for: delay(call))
    if let failure = failure(call) { throw failure }
    return DeviceFrame(
      jpeg: Data([0xFF, 0xD8, UInt8(call)]), size: Size(width: 195, height: 422),
      capturedAt: Date(timeIntervalSince1970: 1000 + Double(call)))
  }
}
