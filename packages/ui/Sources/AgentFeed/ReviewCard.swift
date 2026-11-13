import CrampetDesignSystem
import SwiftUI

/// What the session waits on, at the feed's end: a question, an action to allow, work to approve
/// (shadcn's Confirmation). Its tone says whether it waits (`attention`) or tells how it ended.
public struct ReviewCard<Content: View, Actions: View>: View {
  private let title: Text
  private let systemImage: String
  private let tone: StatusTone
  private let content: Content
  private let actions: Actions

  public init(
    _ title: Text, systemImage: String, tone: StatusTone = .attention,
    @ViewBuilder content: () -> Content, @ViewBuilder actions: () -> Actions
  ) {
    self.title = title
    self.systemImage = systemImage
    self.tone = tone
    self.content = content()
    self.actions = actions()
  }

  public var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    let accent = tone == .neutral ? Color.inkMuted : tone.color
    VStack(alignment: .leading, spacing: 0) {
      Label {
        title
      } icon: {
        Image(systemName: systemImage)
      }
      .font(.callout.weight(.semibold))
      .foregroundStyle(accent)
      .padding(.horizontal, Space.lg)
      .padding(.vertical, Space.sm)
      .frame(maxWidth: .infinity, alignment: .leading)
      .background(tone == .neutral ? Color.raised : accent.opacity(0.06))
      HairlineDivider()
      VStack(alignment: .leading, spacing: Space.md) {
        content
        if Actions.self != EmptyView.self {
          HStack(spacing: Space.sm) { actions }
        }
      }
      .font(.body)
      .foregroundStyle(.ink)
      .padding(Space.lg)
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .background(.surface, in: shape)
    .overlay {
      shape.strokeBorder(
        tone == .neutral ? Color.hairlineStrong : accent.opacity(0.45), lineWidth: Stroke.hairline)
    }
    .clipShape(shape)
    .accessibilityElement(children: .contain)
  }
}

extension ReviewCard where Actions == EmptyView {
  public init(
    _ title: Text, systemImage: String, tone: StatusTone = .attention,
    @ViewBuilder content: () -> Content
  ) {
    self.init(
      title, systemImage: systemImage, tone: tone, content: content, actions: { EmptyView() })
  }
}
