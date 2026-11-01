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
    switch started[session] {
    case .running(let running):
      // Weak, so a mirror left open doesn't keep the session alive once it has ended (#121).
      return try ScreenFrames(rate: rate, scale: scale) { [weak running] in
        try await running?.waitForDevice()
      }
    case .ended:
      // Its driver has stopped with it.
      return try ScreenFrames(rate: rate, scale: scale) { nil }
    case nil:
      throw CrampetError(
        code: .invalidArguments, message: "This engine didn't start the session \(session)")
    }
  }
}
