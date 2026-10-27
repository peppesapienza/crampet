import AppKit
import SwiftUI

/// The device live (D62): the newest frame in a `DeviceFrame` with a LIVE badge, or a still
/// stand-in for the screen while there is none. View-only. The model that streams the frames is
/// Workspace's; this takes plain values.
/// What the mirror shows about its stream.
public enum DeviceMirrorStatus: Sendable, Equatable {
  /// Before the first frame: the session is building or booting.
  case waiting
  /// Frames are arriving, at `framesPerSecond` once it's known.
  case live(framesPerSecond: Double?)
  /// Streaming stopped by the viewer; the last frame stays.
  case stopped
  /// The session ended with its device.
  case ended
  case unavailable(String)
}

/// The device live (D62): the newest frame in a `DeviceFrame` under a LIVE badge, or a still
/// stand-in for the screen while there is none. View-only. The model that streams the frames is
/// Workspace's; this takes plain values.
private let statusRowHeight: CGFloat = 20

public struct DeviceMirror<Accessory: View>: View {
  private let jpeg: Data?
  private let pixelSize: CGSize?
  private let status: DeviceMirrorStatus
  private let accessory: Accessory

  /// - Parameter accessory: sits on the status row's trailing edge, e.g. a button to enlarge.
  public init(
    jpeg: Data?, pixelSize: CGSize?, status: DeviceMirrorStatus,
    @ViewBuilder accessory: () -> Accessory
  ) {
    self.jpeg = jpeg
    self.pixelSize = pixelSize
    self.status = status
    self.accessory = accessory()
  }

  public var body: some View {
    VStack(spacing: Space.sm) {
      // Above the screen, not on it: a badge over the picture would cover its status bar.
      HStack(spacing: Space.sm) {
        if case .live(let framesPerSecond) = status {
          LiveBadge(framesPerSecond: framesPerSecond)
        } else if jpeg != nil, let caption = status.caption {
          Text(caption).font(.caption).foregroundStyle(.inkMuted)
        }
        Spacer(minLength: 0)
        accessory
      }
      .frame(height: statusRowHeight)
      if let jpeg {
        DeviceFrame(jpeg: jpeg, pixelSize: pixelSize ?? .zero)
          .opacity(status.isLive ? 1 : 0.55)
      } else {
        Placeholder(status: status, pixelSize: pixelSize)
      }
    }
  }
}

extension DeviceMirror where Accessory == EmptyView {
  public init(jpeg: Data?, pixelSize: CGSize?, status: DeviceMirrorStatus) {
    self.init(jpeg: jpeg, pixelSize: pixelSize, status: status) { EmptyView() }
  }
}

extension DeviceMirrorStatus {
  fileprivate var isLive: Bool {
    if case .live = self { true } else { false }
  }

  /// What a still screen says about itself.
  fileprivate var caption: LocalizedStringKey? {
    switch self {
    case .waiting: "Waiting for device"
    case .live: nil
    case .stopped: "Paused"
    case .ended: "Session ended"
    case .unavailable: "No live device"
    }
  }
}

/// The screen's shape with nothing on it: why there's no picture, in a few words.
private struct Placeholder: View {
  let status: DeviceMirrorStatus
  let pixelSize: CGSize?

  var body: some View {
    Color.clear
      .aspectRatio(
        pixelSize.map { $0.width / max($0.height, 1) } ?? DeviceFrame.defaultAspectRatio,
        contentMode: .fit
      )
      .overlay {
        let shape = RoundedRectangle(cornerRadius: Radius.sheet * 2, style: .continuous)
        VStack(spacing: Space.sm) {
          if case .waiting = status { ProgressView().controlSize(.small) }
          if let caption = status.caption {
            Text(caption).font(.callout.weight(.medium)).foregroundStyle(.inkMuted)
          }
          if case .unavailable(let message) = status {
            Text(message).font(.caption).foregroundStyle(.inkSubtle).multilineTextAlignment(.center)
          }
        }
        .padding(Space.lg)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.raised, in: shape)
        .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
      }
      .accessibilityElement(children: .combine)
  }
}

private struct LiveBadge: View {
  let framesPerSecond: Double?

  var body: some View {
    StatusBadge("LIVE", tone: .fail)
      .background(.sidebar, in: .rect(cornerRadius: Radius.badge))
      .help(
        framesPerSecond.map {
          Text("\($0, format: .number.precision(.fractionLength(1))) frames a second")
        }
          ?? Text("Measuring the frame rate")
      )
  }
}

#if DEBUG
  /// A screen drawn in place of a recorded one: DesignSystem can't read Workspace's fixtures.
  private let sampleFrame: (jpeg: Data, size: CGSize) = {
    let size = CGSize(width: 397, height: 865)
    let image = NSImage(size: size, flipped: false) { rect in
      NSColor(white: 0.93, alpha: 1).setFill()
      rect.fill()
      NSColor.systemTeal.setFill()
      NSBezierPath(
        roundedRect: CGRect(x: 40, y: 560, width: 317, height: 120), xRadius: 24, yRadius: 24
      ).fill()
      return true
    }
    let bitmap = NSBitmapImageRep(data: image.tiffRepresentation ?? Data())
    return (bitmap?.representation(using: .jpeg, properties: [:]) ?? Data(), size)
  }()

  private struct MirrorStates: View {
    var body: some View {
      HStack(alignment: .top, spacing: Space.lg) {
        mirror(.waiting, frame: false)
        mirror(.live(framesPerSecond: 7.6), frame: true)
        mirror(.stopped, frame: true)
        mirror(.ended, frame: true)
        mirror(.unavailable("This engine didn't start the session."), frame: false)
      }
      .padding(Space.lg)
      .background(.sidebar)
    }

    private func mirror(_ status: DeviceMirrorStatus, frame: Bool) -> some View {
      DeviceMirror(
        jpeg: frame ? sampleFrame.jpeg : nil, pixelSize: frame ? sampleFrame.size : nil,
        status: status
      )
      .frame(width: 130)
    }
  }

  #Preview("States, dark") { MirrorStates().preferredColorScheme(.dark) }
  #Preview("States, light") { MirrorStates().preferredColorScheme(.light) }
#endif
