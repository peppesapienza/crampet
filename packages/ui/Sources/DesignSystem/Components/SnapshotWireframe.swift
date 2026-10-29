import SwiftUI

/// A device's screen drawn as the frames of its elements, from a snapshot rather than a picture:
/// what a step saw, with the element it matched filled and the ones nearest to a miss dashed.
/// Takes plain rects, so it knows nothing of snapshots (DesignSystem can't see the domain).
public struct SnapshotWireframe: View {
  public enum Emphasis: Hashable, Sendable {
    case plain
    /// What the step's selector found.
    case matched
    /// Close to what a failed step looked for.
    case nearest
  }

  public struct Box: Hashable, Sendable, Identifiable {
    public let id: String
    /// In the screen's points, origin top-left.
    public let frame: CGRect
    public let label: String?
    /// What it shows when `label` doesn't fit (`"Continue"` for `button "Continue"`).
    public let shortLabel: String?
    public let emphasis: Emphasis
    /// A surface drawn over the app (an alert), filled so what's under it recedes.
    public let isSurface: Bool

    public init(
      id: String, frame: CGRect, label: String?, shortLabel: String? = nil,
      emphasis: Emphasis = .plain, isSurface: Bool = false
    ) {
      self.id = id
      self.frame = frame
      self.label = label
      self.shortLabel = shortLabel
      self.emphasis = emphasis
      self.isSurface = isSurface
    }
  }

  private let screen: CGSize
  private let boxes: [Box]

  /// Below this height on screen a label wouldn't read.
  private static let labelHeight: CGFloat = 9
  private static let labelInset: CGFloat = 4

  /// - Parameter boxes: back to front; a later one draws over an earlier one.
  public init(screen: CGSize, boxes: [Box]) {
    self.screen = screen
    self.boxes = boxes
  }

  public var body: some View {
    Canvas { context, size in
      guard screen.width > 0, screen.height > 0 else { return }
      let scale = min(size.width / screen.width, size.height / screen.height)
      let glass = Path(
        roundedRect: CGRect(origin: .zero, size: size),
        cornerRadius: size.width * DeviceFrame.cornerRadiusShare, style: .continuous)
      context.fill(glass, with: .color(.canvas))
      context.clip(to: glass)
      let rects = boxes.map { box in
        CGRect(
          x: box.frame.minX * scale, y: box.frame.minY * scale, width: box.frame.width * scale,
          height: box.frame.height * scale)
      }
      for (index, box) in boxes.enumerated() {
        let rect = rects[index]
        guard rect.width >= 1, rect.height >= 1 else { continue }
        let path = Path(roundedRect: rect, cornerRadius: 3)
        if box.isSurface { context.fill(path, with: .color(.surface)) }
        switch box.emphasis {
        case .plain:
          context.stroke(path, with: .color(.hairlineStrong), lineWidth: 1)
        case .matched:
          context.fill(path, with: .color(.glacier.wash))
          context.stroke(path, with: .color(.glacier), lineWidth: 1.5)
        case .nearest:
          context.fill(path, with: .color(.attention.wash))
          context.stroke(
            path, with: .color(.attention), style: StrokeStyle(lineWidth: 1.5, dash: [3, 2]))
        }
        guard rect.height >= Self.labelHeight else { continue }
        // A label cut short, or one over a smaller box (a bar's title over its buttons, a
        // container's over its fields), reads as noise: the tree beside it names them all.
        let lines = [box.label, box.shortLabel].compactMap(\.self).map { label in
          let text = context.resolve(
            Text(label).font(.system(size: 8, design: .monospaced))
              .foregroundStyle(box.emphasis == .plain ? Color.inkMuted : .ink))
          let measured = text.measure(in: CGSize(width: CGFloat.infinity, height: .infinity))
          let line = CGRect(
            x: rect.minX + Self.labelInset, y: rect.midY - measured.height / 2,
            width: measured.width, height: measured.height)
          return (text, line)
        }
        guard let (text, line) = lines.first(where: { $0.1.maxX <= rect.maxX - Self.labelInset })
        else { continue }
        // Of two boxes the same size (a cell and its button), the one drawn later keeps its label.
        let area = rect.width * rect.height
        let isCovered = rects.indices.contains { other in
          let otherArea = rects[other].width * rects[other].height
          return other != index && rects[other].intersects(line)
            && (otherArea < area || (otherArea == area && other > index))
        }
        if !isCovered { context.draw(text, in: line) }
      }
      context.stroke(glass, with: .color(.hairlineStrong), lineWidth: 1.5)
    }
    .aspectRatio(
      screen.width > 0 && screen.height > 0
        ? screen.width / screen.height : DeviceFrame.defaultAspectRatio,
      contentMode: .fit
    )
    .accessibilityLabel("Wireframe of the screen")
  }
}

#Preview {
  SnapshotWireframe(
    screen: CGSize(width: 402, height: 874),
    boxes: [
      .init(
        id: "1", frame: CGRect(x: 16, y: 120, width: 370, height: 46), label: "Single-use card"),
      .init(
        id: "2", frame: CGRect(x: 16, y: 370, width: 370, height: 46),
        label: "button \"Delete card\""),
      .init(
        id: "3", frame: CGRect(x: 66, y: 330, width: 270, height: 190), label: nil, isSurface: true),
      .init(id: "4", frame: CGRect(x: 66, y: 470, width: 135, height: 50), label: "\"Cancel\""),
      .init(
        id: "5", frame: CGRect(x: 201, y: 470, width: 135, height: 50), label: "\"Delete card\"",
        emphasis: .nearest),
    ]
  )
  .frame(width: 220)
  .padding()
  .background(.sidebar)
}
