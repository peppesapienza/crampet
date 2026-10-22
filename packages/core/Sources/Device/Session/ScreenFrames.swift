import CrampetPrimitives
import Foundation
import Synchronization

/// A device's screen as a stream of frames for a live mirror (D62, docs/device-layer/interfaces.md
/// §1.3): at most `rate` a second, each `scale` of the screen's pixels, the newest only when the
/// consumer is slow.
///
/// Iterating starts the polling and ending the iteration (a `break`, a cancelled task, dropping the
/// iterator) stops it. A frame that fails is skipped. The stream ends only when the consumer stops
/// or the driver is gone: `DRIVER_UNAVAILABLE` for several requests in a row. It doesn't go through
/// `DeviceSession`'s turns, so frames never wait for a snapshot or an action; the driver
/// captures off the main thread, which costs commands nothing.
public struct ScreenFrames: AsyncSequence, Sendable {
  public typealias Element = DeviceFrame

  /// Two requests in flight give ~9.5 fps against ~7.5 with one (spike #134): a capture takes
  /// ~100 ms whatever the size, and the second hides the round trip.
  static let requestsInFlight = 2
  /// Requests in a row that can't reach the driver before it counts as gone: a refused connection
  /// under load may pass, a stopped driver doesn't.
  static let unreachableLimit = 5

  public let rate: Double
  public let scale: Double
  private let driver: any UIDriver

  /// - Parameters:
  ///   - rate: The most frames a second; a capture takes ~100 ms, so ~10 is the ceiling.
  ///   - scale: Of the screen's pixels, in (0, 1].
  /// - Throws: `INVALID_ARGS` for a `rate` or `scale` out of range.
  public init(of driver: some UIDriver, rate: Double = 8, scale: Double = 0.5) throws {
    try Self.check(rate: rate, scale: scale)
    self.driver = driver
    self.rate = rate
    self.scale = scale
  }

  /// - Throws: `INVALID_ARGS` for a `rate` or `scale` out of range.
  public static func check(rate: Double, scale: Double) throws {
    guard rate > 0, rate.isFinite, scale > 0, scale <= 1 else {
      throw CrampetError(
        code: .invalidArguments,
        message: "Frames need a rate above 0 and a scale in (0, 1], not \(rate) and \(scale)")
    }
  }

  public func makeAsyncIterator() -> AsyncThrowingStream<DeviceFrame, any Error>.Iterator {
    let (stream, continuation) = AsyncThrowingStream.makeStream(
      of: DeviceFrame.self, throwing: (any Error).self, bufferingPolicy: .bufferingNewest(1))
    let polling = Task { await poll(into: continuation) }
    // Polling outlives this call and is driven by nobody's `await`: the stream's end is what stops
    // it, so a structured scope can't hold it.
    continuation.onTermination = { _ in polling.cancel() }
    return stream.makeAsyncIterator()
  }

  /// What the pollers share: the newest frame handed out, so a slow capture that finishes after a
  /// later one is dropped, and how many requests in a row couldn't reach the driver.
  private struct Progress {
    var newest: Date?
    var unreachable = 0
  }

  private func poll(into continuation: AsyncThrowingStream<DeviceFrame, any Error>.Continuation)
    async
  {
    let progress = Mutex(Progress())
    let period = Duration.seconds(1 / rate)
    await withTaskGroup(of: Void.self) { group in
      for slot in 0..<Self.requestsInFlight {
        group.addTask {
          // Each poller starts a request every `requestsInFlight` periods, staggered, which is
          // `rate` a second together; a capture slower than that sets the pace.
          let clock = ContinuousClock()
          var next = clock.now + period * slot
          while !Task.isCancelled {
            try? await clock.sleep(until: next)
            let started = clock.now
            do {
              let frame = try await driver.screenFrame(scale: scale)
              let isNew = progress.withLock { progress in
                progress.unreachable = 0
                defer {
                  progress.newest = Swift.max(progress.newest ?? frame.capturedAt, frame.capturedAt)
                }
                return progress.newest.map { frame.capturedAt > $0 } ?? true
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
                continuation.finish(throwing: error)
                return
              }
            } catch {
              // Skipped: the next request tries again.
            }
            next = Swift.max(started + period * Self.requestsInFlight, clock.now)
          }
        }
      }
    }
    continuation.finish()
  }
}
