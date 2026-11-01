import SwiftUI

/// A titled group in the window's inspector, as the prototype draws it: an uppercase caption over
/// its rows, flat on the sidebar rather than in a grouped form's box.
public struct InspectorSection<Content: View, Footer: View>: View {
  private let title: LocalizedStringKey
  private let content: Content
  private let footer: Footer

  public init(
    _ title: LocalizedStringKey, @ViewBuilder content: () -> Content,
    @ViewBuilder footer: () -> Footer
  ) {
    self.title = title
    self.content = content()
    self.footer = footer()
  }

  public init(_ title: LocalizedStringKey, @ViewBuilder content: () -> Content)
  where Footer == EmptyView {
    self.init(title, content: content) { EmptyView() }
  }

  public var body: some View {
    // The prototype's 16 pt under the title, with rows and the footer on the scale's 8.
    VStack(alignment: .leading, spacing: 0) {
      SectionLabel(title)
        .padding(.bottom, Space.lg)
      VStack(alignment: .leading, spacing: Space.sm) { content }
        .font(.callout)
        .labeledContentStyle(.inspector)
      footer
        .font(.callout)
        .foregroundStyle(.inkSubtle)
        .padding(.top, Space.sm)
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }
}

/// An inspector row: the name subtle on the leading edge, the value on the trailing one.
public struct InspectorLabeledContentStyle: LabeledContentStyle {
  public func makeBody(configuration: Configuration) -> some View {
    HStack(alignment: .firstTextBaseline, spacing: Space.md) {
      configuration.label.foregroundStyle(.inkSubtle)
      Spacer(minLength: Space.md)
      configuration.content
        .foregroundStyle(.ink)
        .multilineTextAlignment(.trailing)
    }
  }
}

extension LabeledContentStyle where Self == InspectorLabeledContentStyle {
  public static var inspector: Self { InspectorLabeledContentStyle() }
}
