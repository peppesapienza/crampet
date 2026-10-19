import SwiftUI

/// A status in words on its tone's wash: `StatusBadge("Executing", tone: .running)`. The caller
/// owns the words; Features adds `init(_ state: SessionState)` and the like.
public struct StatusBadge: View {
  private let title: Text
  private let systemImage: String?
  private let tone: StatusTone

  private static let height: CGFloat = 20

  /// - Parameter systemImage: shown in place of the dot, e.g. a sparkle for an agent's proposal.
  public init(_ titleKey: LocalizedStringKey, systemImage: String? = nil, tone: StatusTone) {
    self.init(title: Text(titleKey), systemImage: systemImage, tone: tone)
  }

  @_disfavoredOverload
  public init(_ title: some StringProtocol, systemImage: String? = nil, tone: StatusTone) {
    self.init(title: Text(title), systemImage: systemImage, tone: tone)
  }

  private init(title: Text, systemImage: String?, tone: StatusTone) {
    self.title = title
    self.systemImage = systemImage
    self.tone = tone
  }

  public var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.badge, style: .continuous)
    HStack(spacing: Space.xs) {
      if let systemImage {
        Image(systemName: systemImage).imageScale(.small)
      } else {
        StatusDot(tone)
      }
      title
    }
    .font(.caption.weight(.medium))
    .lineLimit(1)
    .foregroundStyle(tone == .neutral ? .inkMuted : tone.color)
    .padding(.horizontal, Space.sm)
    .frame(height: Self.height)
    .background(tone == .neutral ? .clear : tone.color.wash, in: shape)
    .overlay {
      // A neutral badge has no hue to wash with, so it's outlined instead.
      if tone == .neutral {
        shape.strokeBorder(.hairlineStrong, lineWidth: Stroke.hairline)
      }
    }
    .accessibilityElement(children: .combine)
  }
}
