import CrampetPrimitives
import Foundation
import Synchronization

/// A device's screen as frames for a live mirror (D62): at most `rate` a second, each `scale` of
/// the screen's pixels, the newest only when the consumer is slow. Iterating starts the polling
/// and ending the iteration stops it. See docs/device-layer/interfaces.md §1.3.
public struct ScreenFrames: AsyncSequence, Sendable {
  public static let defaultRate = 8.0
  public static let defaultScale = 0.5

  /// Two requests in flight give ~9.5 fps against ~7.5 with one (spike #134): a capture takes
  /// ~100 ms whatever the size, and the second hides the round trip.
  static let requestsInFlight = 2
  /// Requests in a row that can't reach the driver before it counts as gone: a refused connection
  /// under load may pass, a stopped driver doesn't.
  static let unreachableLimit = 5

  private let rate: Double
  private let scale: Double
  private let device: @Sendable () async throws -> (any UIDriver)?

  /// - Parameters:
  ///   - rate: The most frames a second; a capture takes ~100 ms, so ~10 is the ceiling.
  ///   - scale: Of the screen's pixels, in (0, 1].
  ///   - device: The driver to poll, awaited when iteration starts; `nil` ends the stream. Asked
  ///     again when the driver turns out to be gone: `nil` then means it went away on purpose, and
  ///     the stream ends without an error.
  /// - Throws: `INVALID_ARGS` for a `rate` or `scale` out of range.
  public init(
    rate: Double = defaultRate, scale: Double = defaultScale,
    device: @escaping @Sendable () async throws -> (any UIDriver)?
  ) throws {
    guard rate > 0, rate.isFinite, scale > 0, scale <= 1 else {
      throw CrampetError(
        code: .invalidArguments,
        message: "Frames need a rate above 0 and a scale in (0, 1], not \(rate) and \(scale)")
    }
    self.rate = rate
    self.scale = scale
    self.device = device
  }

  public init(
    of driver: some UIDriver, rate: Double = defaultRate, scale: Double = defaultScale
  ) throws {
    try self.init(rate: rate, scale: scale) { driver }
  }

  public func makeAsyncIterator() -> AsyncThrowingStream<DeviceFrame, any Error>.Iterator {
    let (stream, continuation) = AsyncThrowingStream.makeStream(
      of: DeviceFrame.self, throwing: (any Error).self, bufferingPolicy: .bufferingNewest(1))
    let polling = Task {
      do {
        if let driver = try await device() { await poll(driver, into: continuation) }
        continuation.finish()
      } catch {
        continuation.finish(throwing: error)
      }
    }
    // Polling outlives this call and is driven by nobody's `await`: the stream's end is what stops
    // it, so a structured scope can't hold it.
    continuation.onTermination = { _ in polling.cancel() }
    return stream.makeAsyncIterator()
  }

  /// What the pollers share: the newest frame handed out, so a slow capture that finishes after a
  /// later one is dropped, and how many requests in a row couldn't reach the driver.
  private final class Progress: Sendable {
    struct State {
      var newest: Date?
      var unreachable = 0
    }

    private let state = Mutex(State())

    func withLock<T: Sendable>(_ body: (inout State) -> T) -> T { state.withLock { body(&$0) } }
  }

  private typealias Continuation = AsyncThrowingStream<DeviceFrame, any Error>.Continuation

  private func poll(_ driver: any UIDriver, into continuation: Continuation) async {
    let progress = Progress()
    await withTaskGroup(of: Void.self) { group in
      for slot in 0..<Self.requestsInFlight {
        group.addTask { await run(slot, of: driver, progress, into: continuation) }
      }
    }
  }

  /// Starts a request every `requestsInFlight` periods, staggered from the other slots by one, which
  /// is `rate` a second together; a capture slower than that sets the pace.
  private func run(
    _ slot: Int, of driver: any UIDriver, _ progress: Progress,
    into continuation: Continuation
  ) async {
    let clock = ContinuousClock()
    let period = Duration.seconds(1 / rate)
    var next = clock.now + period * slot
    while !Task.isCancelled {
      try? await clock.sleep(until: next)
      let started = clock.now
      do {
        let frame = try await driver.screenFrame(scale: scale)
        let isNew = progress.withLock { progress in
          progress.unreachable = 0
          if let newest = progress.newest, frame.capturedAt <= newest { return false }
          progress.newest = frame.capturedAt
          return true
        }
        if isNew, case .terminated = continuation.yield(frame) { return }
      } catch is CancellationError {
        return
      } catch let error as CrampetError where error.code == .driverUnavailable {
        let gone = progress.withLock { progress in
          progress.unreachable += 1
          return progress.unreachable >= Self.unreachableLimit
        }
        if gone {
          await end(continuation, unreachable: error)
          return
        }
      } catch {
        // A failed frame is skipped.
      }
      next = Swift.max(started + period * Self.requestsInFlight, clock.now)
    }
  }

  private func end(_ continuation: Continuation, unreachable error: CrampetError) async {
    let stopped = (try? await device()) == nil
    continuation.finish(throwing: stopped ? nil : error)
  }
}
