import CrampetDevice
import CrampetPrimitives

/// What the app needs from `Engine.screenFrames`: a session's device as frames (D62). The engine
/// conforms (`Engine+DeviceStreaming.swift`); previews and tests use `FrameReplay`.
public protocol DeviceStreaming: Sendable {
  /// The frames of `session`'s device, `scale` of its pixels. Iterating waits for the device and
  /// polls it only while it runs; the sequence ends without an error once the device is gone.
  ///
  /// - Throws: `INVALID_ARGS` for a session this engine didn't start.
  func frames(of session: SessionID, scale: Double) async throws
    -> any (AsyncSequence<DeviceFrame, any Error> & Sendable)
}
