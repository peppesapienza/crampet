import CrampetDevice
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetWorkspace

@MainActor
struct DeviceMirrorModelTests {
  let session = SessionID()

  @Test func waitsForTheFirstFrame() {
    let model = DeviceMirrorModel(devices: FakeDevices(.canned([])))

    #expect(model.phase == .waiting)
    #expect(model.jpeg == nil)
  }

  @Test func showsTheNewestFrameAndEndsWithTheDevice() async {
    let model = DeviceMirrorModel(devices: FakeDevices(.canned([.sample(1), .sample(2)])))

    await model.mirror(session, scale: 0.33)

    #expect(model.jpeg == DeviceFrame.sample(2).jpeg)
    #expect(model.pixelSize == CGSize(width: 397, height: 865))
    #expect(model.phase == .ended)
  }

  @Test func isLiveFromTheFirstFrameOn() async throws {
    let devices = FakeDevices(.open)
    let model = DeviceMirrorModel(devices: devices)
    let streaming = Task { await model.mirror(session, scale: 0.33) }

    await devices.send(.sample(1))
    try await waitUntil { model.phase == .live }

    streaming.cancel()
    await streaming.value
    #expect(model.phase == .stopped)
    #expect(model.jpeg == DeviceFrame.sample(1).jpeg)
  }

  @Test func asksForTheScaleItShows() async {
    let devices = FakeDevices(.canned([]))
    let model = DeviceMirrorModel(devices: devices)

    await model.mirror(session, scale: 0.5)

    #expect(await devices.requests.map(\.scale) == [0.5])
  }

  @Test func measuresTheFrameRate() async {
    let start = Date(timeIntervalSince1970: 1_000)
    let frames = (0..<5).map { DeviceFrame.sample($0, at: start + Double($0) * 0.125) }
    let model = DeviceMirrorModel(devices: FakeDevices(.canned(frames)))

    await model.mirror(session, scale: 0.33)

    #expect(model.framesPerSecond == 8)
  }

  @Test func keepsWhyThereAreNoFrames() async {
    let error = CrampetError(code: .invalidArguments, message: "not started here")
    let model = DeviceMirrorModel(devices: FakeDevices(.failing(error)))

    await model.mirror(session, scale: 0.33)

    #expect(model.phase == .unavailable(error))
    #expect(model.jpeg == nil)
  }

  @Test func aStreamThatFailsLaterKeepsTheLastFrame() async {
    let error = CrampetError(code: .driverUnavailable, message: "gone")
    let devices = FakeDevices(.canned([.sample(1)], thenFailing: error))
    let model = DeviceMirrorModel(devices: devices)

    await model.mirror(session, scale: 0.33)

    #expect(model.phase == .unavailable(error))
    #expect(model.jpeg == DeviceFrame.sample(1).jpeg)
  }

  @Test func mirroringTheSameSessionAgainKeepsItsFrame() async throws {
    let devices = FakeDevices(.open)
    let model = DeviceMirrorModel(devices: devices)
    let first = Task { await model.mirror(session, scale: 0.33) }
    await devices.send(.sample(1))
    try await waitUntil { model.phase == .live }
    first.cancel()
    await first.value

    let second = Task { await model.mirror(session, scale: 0.5) }
    while await devices.requests.count < 2 { try await Task.sleep(for: .milliseconds(10)) }
    // The old frame stays, but it isn't live until a new one arrives.
    #expect(model.jpeg == DeviceFrame.sample(1).jpeg)
    #expect(model.phase == .stopped)
    await devices.send(.sample(2))
    try await waitUntil { model.phase == .live }
    second.cancel()
    await second.value

    #expect(model.jpeg == DeviceFrame.sample(2).jpeg)
    #expect(await devices.requests.map(\.scale) == [0.33, 0.5])
  }

  @Test func anotherSessionStartsEmpty() async throws {
    let devices = FakeDevices(.open)
    let model = DeviceMirrorModel(devices: devices)
    let first = Task { await model.mirror(session, scale: 0.33) }
    await devices.send(.sample(1))
    try await waitUntil { model.phase == .live }
    first.cancel()
    await first.value

    let second = Task { await model.mirror(SessionID(), scale: 0.33) }
    try await waitUntil { model.phase == .waiting }
    second.cancel()
    await second.value

    #expect(model.jpeg == nil)
    #expect(model.framesPerSecond == nil)
  }

  @Test func replaysRecordedFramesInOrder() async throws {
    let replay = FrameReplay.fixture("fixture-flows", rate: 1_000, loops: false)
    let model = DeviceMirrorModel(devices: replay)

    await model.mirror(session, scale: 0.33)

    #expect(model.phase == .ended)
    #expect(model.jpeg != nil)
    #expect(model.pixelSize?.width == 398)
  }
}

@MainActor
private func waitUntil(_ condition: () -> Bool) async throws {
  for _ in 0..<200 where !condition() { try await Task.sleep(for: .milliseconds(10)) }
  #expect(condition())
}

/// Serves canned frames, or whatever a test sends.
private actor FakeDevices: DeviceStreaming {
  enum Script {
    case canned([DeviceFrame], thenFailing: CrampetError? = nil)
    case failing(CrampetError)
    /// Frames arrive as the test sends them, and never end.
    case open

  }

  struct Request: Sendable { let session: SessionID, scale: Double }

  private let script: Script
  /// Of the latest `.open` stream.
  private var continuation: AsyncThrowingStream<DeviceFrame, any Error>.Continuation?
  private(set) var requests: [Request] = []

  init(_ script: Script) {
    self.script = script
  }

  /// Frames sent before the model asked for its stream.
  private var early: [DeviceFrame] = []

  func send(_ frame: DeviceFrame) {
    if let continuation { continuation.yield(frame) } else { early.append(frame) }
  }

  func frames(of session: SessionID, scale: Double) async throws
    -> any (AsyncSequence<DeviceFrame, any Error> & Sendable)
  {
    requests.append(Request(session: session, scale: scale))
    switch script {
    case .failing(let error):
      throw error
    case .open:
      let (stream, continuation) = AsyncThrowingStream<DeviceFrame, any Error>.makeStream()
      self.continuation = continuation
      for frame in early { continuation.yield(frame) }
      early = []
      return stream
    case .canned(let frames, let error):
      let (stream, continuation) = AsyncThrowingStream<DeviceFrame, any Error>.makeStream()
      for frame in frames { continuation.yield(frame) }
      continuation.finish(throwing: error)
      return stream
    }
  }
}

extension DeviceFrame {
  fileprivate static func sample(_ number: Int, at capturedAt: Date = .now) -> DeviceFrame {
    DeviceFrame(
      jpeg: Data("frame \(number)".utf8), size: Size(width: 397, height: 865),
      capturedAt: capturedAt)
  }
}
