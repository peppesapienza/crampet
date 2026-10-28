import AppKit
import SwiftUI

/// A picture of a device's screen in the shape of its glass: a recorded JPEG frame, drawn at its
/// own aspect ratio inside a hairline.
public struct DeviceFrame: View, Equatable {
  private let jpeg: Data
  private let image: NSImage?
  private let pixelSize: CGSize

  /// The corner radius of an iPhone's glass as a share of its width.
  private static let cornerRadiusShare: CGFloat = 0.14
  /// What a screen is before any frame says otherwise: an iPhone's.
  static let defaultAspectRatio: CGFloat = 397 / 865

  /// - Parameters:
  ///   - jpeg: the frame's image data.
  ///   - pixelSize: its size in pixels, for the aspect ratio.
  public init(jpeg: Data, pixelSize: CGSize) {
    self.jpeg = jpeg
    image = NSImage(data: jpeg)
    self.pixelSize = pixelSize
  }

  /// Lets `.equatable()` skip redrawing, and so decoding, a frame that hasn't changed.
  nonisolated public static func == (lhs: Self, rhs: Self) -> Bool {
    lhs.pixelSize == rhs.pixelSize && lhs.jpeg == rhs.jpeg
  }

  public var body: some View {
    Color.clear
      .aspectRatio(aspectRatio, contentMode: .fit)
      .overlay {
        GeometryReader { geometry in
          let shape = RoundedRectangle(
            cornerRadius: geometry.size.width * Self.cornerRadiusShare, style: .continuous)
          Group {
            if let image {
              Image(nsImage: image).resizable().interpolation(.medium)
            } else {
              Color.raised
            }
          }
          .clipShape(shape)
          .overlay { shape.strokeBorder(.hairlineStrong, lineWidth: Stroke.hairline) }
        }
      }
      .accessibilityLabel("Device screen")
  }

  private var aspectRatio: CGFloat {
    pixelSize.width > 0 && pixelSize.height > 0
      ? pixelSize.width / pixelSize.height : Self.defaultAspectRatio
  }
}
