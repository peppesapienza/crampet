import CrampetDevice
import CrampetPrimitives
import Foundation
import Observation

/// A session's device as the live mirror shows it (D62): follows `DeviceStreaming` and keeps the
/// newest frame. A view calls `mirror` from its `.task`, so hiding the mirror or leaving the
/// screen cancels it and stops the capture; the session goes on in Engine. Each mirror has its
/// own model, as each asks for its own scale.
@MainActor @Observable
public final class DeviceMirrorModel {
  public enum Phase: Sendable, Equatable {
    /// Before the first frame: the session is still building or booting.
    case waiting
    case live
    /// The viewer stopped it (hidden, or another mirror took over); the last frame stays.
    case stopped
    /// The device is gone: the session ended.
    case ended
    /// No stream for this session: another process runs it, or the driver is lost.
    case unavailable(CrampetError)
  }

  public private(set) var phase = Phase.waiting
  /// The newest frame, as JPEG.
  public private(set) var jpeg: Data?
  /// The newest frame's size in pixels.
  public private(set) var pixelSize: CGSize?
  public var framesPerSecond: Double? { rate.perSecond }

  @ObservationIgnored private let devices: any DeviceStreaming
  @ObservationIgnored private var session: SessionID?
  private var rate = FrameRate()

  public init(devices: some DeviceStreaming) {
    self.devices = devices
  }

  /// Applies the frames of `id`'s device, `scale` of its pixels, until the device is gone or the
  /// caller is cancelled. Mirroring the same session again keeps its last frame on screen until
  /// a new one arrives; another session starts empty.
  public func mirror(_ id: SessionID, scale: Double) async {
    if session != id {
      session = id
      jpeg = nil
      pixelSize = nil
    }
    // The last frame is stale until a new one arrives, so it isn't live yet.
    phase = jpeg == nil ? .waiting : .stopped
    rate = FrameRate()
    do {
      for try await frame in try await devices.frames(of: id, scale: scale) {
        jpeg = frame.jpeg
        pixelSize = CGSize(width: frame.size.width, height: frame.size.height)
        rate.record(frame.capturedAt)
        phase = .live
      }
      phase = Task.isCancelled ? .stopped : .ended
    } catch is CancellationError {
      phase = .stopped
    } catch {
      phase = .unavailable(CrampetError(wrapping: error))
    }
  }
}
