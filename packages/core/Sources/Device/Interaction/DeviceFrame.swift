import CrampetPrimitives
import Foundation

/// One picture of a device's screen, for a live mirror (D62).
public struct DeviceFrame: Sendable, Hashable {
  public let jpeg: Data
  /// In pixels, after scaling.
  public let size: Size
  /// When the device captured it.
  public let capturedAt: Date

  public init(jpeg: Data, size: Size, capturedAt: Date) {
    self.jpeg = jpeg
    self.size = size
    self.capturedAt = capturedAt
  }
}
