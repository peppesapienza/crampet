import SwiftUI

/// A page of the window's content column: its header, then its content, inside the prototype's
/// margins. A page whose content scrolls on its own (an editor) passes `scrolls: false` and fills
/// the column instead.
public struct Page<Header: View, Content: View>: View {
  private let scrolls: Bool
  private let header: Header
  private let content: Content

  public init(
    scrolls: Bool = true, @ViewBuilder header: () -> Header, @ViewBuilder content: () -> Content
  ) {
    self.scrolls = scrolls
    self.header = header()
    self.content = content()
  }

  public var body: some View {
    let page = VStack(alignment: .leading, spacing: Space.lg) {
      header
      content
    }
    .padding(Space.xl)
    .frame(maxWidth: .infinity, alignment: .leading)
    if scrolls {
      ScrollView { page }
    } else {
      page.frame(maxHeight: .infinity, alignment: .top)
    }
  }
}

/// A page's title over a subtle line, its actions on the trailing edge, as the prototype's
/// `h-row`.
public struct PageHeader<Title: View, Subtitle: View, Actions: View>: View {
  private let title: Title
  private let subtitle: Subtitle
  private let actions: Actions

  public init(
    @ViewBuilder title: () -> Title, @ViewBuilder subtitle: () -> Subtitle,
    @ViewBuilder actions: () -> Actions
  ) {
    self.title = title()
    self.subtitle = subtitle()
    self.actions = actions()
  }

  public var body: some View {
    HStack(alignment: .top, spacing: Space.lg) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        title
          .font(.title2.weight(.semibold))
          .foregroundStyle(.ink)
        subtitle
          .font(.callout)
          .foregroundStyle(.inkSubtle)
      }
      Spacer(minLength: Space.md)
      actions
    }
  }
}

extension PageHeader where Title == Text, Subtitle == Text {
  public init(_ title: Text, subtitle: Text, @ViewBuilder actions: () -> Actions) {
    self.init(title: { title }, subtitle: { subtitle }, actions: actions)
  }
}

extension PageHeader where Title == Text, Subtitle == Text, Actions == EmptyView {
  public init(_ title: Text, subtitle: Text) {
    self.init(title, subtitle: subtitle) { EmptyView() }
  }
}
