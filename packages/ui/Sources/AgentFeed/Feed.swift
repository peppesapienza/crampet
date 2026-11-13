import CrampetDesignSystem
import SwiftUI

/// An agent session as a feed: one readable column of messages, traces and the card that waits,
/// over a docked composer. It's read from its end, so it opens there and stays there as it grows.
public struct Feed<Content: View, Composer: View>: View {
  private let content: Content
  private let composer: Composer

  /// The column's width: a line of prose stays near 90 characters at the body size.
  public static var columnWidth: CGFloat { 720 }

  public init(@ViewBuilder content: () -> Content, @ViewBuilder composer: () -> Composer) {
    self.content = content()
    self.composer = composer()
  }

  public var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: Space.md) { content }
        .frame(maxWidth: Self.columnWidth, alignment: .leading)
        .padding(.horizontal, Space.xl)
        .padding(.vertical, Space.lg)
        .frame(maxWidth: .infinity)
    }
    .defaultScrollAnchor(.bottom, for: .initialOffset)
    .defaultScrollAnchor(.bottom, for: .sizeChanges)
    .safeAreaInset(edge: .bottom, spacing: 0) {
      VStack(spacing: 0) {
        HairlineDivider()
        composer
          .frame(maxWidth: Self.columnWidth)
          .padding(.horizontal, Space.xl)
          .padding(.top, Space.md)
          .padding(.bottom, Space.lg)
          .frame(maxWidth: .infinity)
      }
      .background(.canvas)
    }
  }
}

extension Feed where Composer == EmptyView {
  public init(@ViewBuilder content: () -> Content) {
    self.init(content: content, composer: { EmptyView() })
  }
}
