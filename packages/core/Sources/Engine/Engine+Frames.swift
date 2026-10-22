import CrampetDevice
import CrampetPrimitives
import Foundation

extension Engine {
  /// The device frames of a session this engine started, for the app's live mirror (D62). Iterating
  /// waits for the session's device and polls it; the sequence ends, without an error, once the
  /// session's driver has stopped. See docs/08-interfaces.md §3.
  ///
  /// - Throws: `INVALID_ARGS` for a session this engine didn't start, or a `rate` or `scale` out of
  ///   range.
  public func screenFrames(
    of session: SessionID, rate: Double = ScreenFrames.defaultRate,
    scale: Double = ScreenFrames.defaultScale
  ) throws -> ScreenFrames {
    guard let running = sessions[session] else {
      throw CrampetError(
        code: .invalidArguments, message: "This engine didn't start the session \(session)")
    }
    return try ScreenFrames(rate: rate, scale: scale) { try await running.waitForDevice() }
  }
}
