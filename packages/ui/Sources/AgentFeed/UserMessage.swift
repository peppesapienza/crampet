import CrampetDesignSystem
import SwiftUI

/// What the person wrote, on the trailing side as a bubble: the feed's other voice.
public struct UserMessage: View {
  private let text: Text

  public init(_ text: Text) {
    self.text = text
  }

  public init(_ text: String) {
    self.text = Text(text)
  }

  public var body: some View {
    HStack {
      Spacer(minLength: Space.xxl * 2)
      text
        .font(.body)
        .foregroundStyle(.ink)
        .textSelection(.enabled)
        .padding(.horizontal, Space.md)
        .padding(.vertical, Space.sm)
        .background(
          .raised,
          in: UnevenRoundedRectangle(
            topLeadingRadius: Radius.sheet, bottomLeadingRadius: Radius.sheet,
            bottomTrailingRadius: Radius.badge, topTrailingRadius: Radius.sheet,
            style: .continuous))
    }
  }
}

/// A decision the person made, folded to one trailing line: "You approved the plan".
public struct UserNote: View {
  private let text: Text

  public init(_ text: Text) {
    self.text = text
  }

  public var body: some View {
    HStack {
      Spacer(minLength: Space.xxl)
      Label {
        text.multilineTextAlignment(.trailing)
      } icon: {
        Image(systemName: "person.fill").imageScale(.small)
      }
      .font(.callout)
      .foregroundStyle(.inkSubtle)
      .textSelection(.enabled)
    }
  }
}

/// A divider between the feed's stretches, such as a session's phases.
public struct FeedMarker: View {
  private let title: Text
  private let detail: Text?

  public init(_ title: Text, detail: Text? = nil) {
    self.title = title
    self.detail = detail
  }

  public var body: some View {
    HStack(spacing: Space.sm) {
      title.font(.caption.weight(.semibold)).textCase(.uppercase).kerning(0.6)
      if let detail { detail.font(.caption.monospaced()).monospacedDigit() }
      Rectangle().fill(.hairline).frame(height: Stroke.hairline)
    }
    .foregroundStyle(.inkSubtle)
    .accessibilityElement(children: .combine)
  }
}

/// A mono chip for context that stays in view: the model and what the session spent.
public struct ContextChip: View {
  private let text: Text

  public init(_ text: Text) {
    self.text = text
  }

  public var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
    text
      .font(.subheadline.monospaced())
      .monospacedDigit()
      .foregroundStyle(.inkMuted)
      .lineLimit(1)
      .padding(.horizontal, Space.sm)
      .padding(.vertical, Space.xxs)
      .background(.surface, in: shape)
      .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
  }
}

/// Where the session stands, as a chip beside the context one: a dot in the tone, the words in
/// ink, so the header stays quiet while the feed's card carries the color.
public struct StatusChip: View {
  private let title: Text
  private let tone: StatusTone

  public init(_ title: Text, tone: StatusTone) {
    self.title = title
    self.tone = tone
  }

  public var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
    HStack(spacing: Space.xs) {
      StatusDot(tone)
      title
    }
    .font(.callout.weight(.medium))
    .foregroundStyle(.inkMuted)
    .lineLimit(1)
    .padding(.horizontal, Space.sm)
    .padding(.vertical, Space.xxs)
    .background(.surface, in: shape)
    .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
    .accessibilityElement(children: .combine)
  }
}
