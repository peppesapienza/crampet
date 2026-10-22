import CrampetDevice
import CrampetPrimitives
import Foundation

// The live mirror (D62): the app follows the device of a session this engine started, as frames.

extension Engine {
  /// The device frames of a session this engine started, for the app's live mirror: at most `rate`
  /// a second, each `scale` of the screen's pixels. Nothing is captured until the result is
  /// iterated, or after that ends.
  ///
  /// Iterating waits for the device if the session hasn't started it yet. The stream ends, without
  /// an error, once the session has ended and its driver stopped; frames that fail are skipped.
  ///
  /// - Throws: `INVALID_ARGS` for a session this engine didn't start, or a `rate` or `scale` out of
  ///   range.
  public func screenFrames(of session: SessionID, rate: Double = 8, scale: Double = 0.5) throws
    -> SessionScreenFrames
  {
    guard let running = sessions[session] else {
      throw CrampetError(
        code: .invalidArguments, message: "This engine didn't start the session \(session)")
    }
    try ScreenFrames.check(rate: rate, scale: scale)
    return SessionScreenFrames(session: running, rate: rate, scale: scale)
  }
}

/// A run session's `ScreenFrames`, which wait for the session's device to come up.
public struct SessionScreenFrames: AsyncSequence, Sendable {
  public typealias Element = DeviceFrame

  let session: RunSession
  let rate: Double
  let scale: Double

  public func makeAsyncIterator() -> AsyncThrowingStream<DeviceFrame, any Error>.Iterator {
    let (stream, continuation) = AsyncThrowingStream.makeStream(
      of: DeviceFrame.self, throwing: (any Error).self, bufferingPolicy: .bufferingNewest(1))
    // Waiting for the device and polling it outlive this call; the stream's end stops them.
    let following = Task {
      do {
        guard let device = try await session.waitForDevice() else {
          continuation.finish()
          return
        }
        for try await frame in try ScreenFrames(of: device, rate: rate, scale: scale) {
          continuation.yield(frame)
        }
        continuation.finish()
      } catch let error as CrampetError where error.code == .driverUnavailable {
        // The driver stopping with the session is how the stream ends; one gone otherwise isn't.
        let stopped = await session.device == nil
        continuation.finish(throwing: stopped ? nil : error)
      } catch {
        continuation.finish(throwing: error)
      }
    }
    continuation.onTermination = { _ in following.cancel() }
    return stream.makeAsyncIterator()
  }
}
