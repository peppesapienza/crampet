import CrampetDevice
import CrampetEngine
import CrampetPrimitives

extension Engine: DeviceStreaming {
  public func frames(of session: SessionID, scale: Double) throws
    -> any (AsyncSequence<DeviceFrame, any Error> & Sendable)
  {
    try screenFrames(of: session, scale: scale)
  }
}
