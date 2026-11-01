import SwiftUI

/// A flat content panel: surface on canvas, a hairline instead of a shadow (D56). On its own its
/// content is padded; under a title bar, as the prototype's `panel-h`, the content is rows that
/// pad themselves, as a table's.
public struct Panel<Trailing: View, Content: View>: View {
  private let title: Text?
  private let trailing: Trailing
  private let content: Content

  public init(
    _ title: Text, @ViewBuilder trailing: () -> Trailing, @ViewBuilder content: () -> Content
  ) {
    self.title = title
    self.trailing = trailing()
    self.content = content()
  }

  public var body: some View {
    if let title {
      VStack(spacing: 0) {
        HStack(spacing: Space.sm) {
          title.font(.callout.weight(.semibold)).foregroundStyle(.ink)
          Spacer(minLength: Space.sm)
          trailing.font(.callout).foregroundStyle(.inkSubtle)
        }
        .lineLimit(1)
        .padding(.horizontal, Space.lg)
        .padding(.vertical, Space.sm)
        HairlineDivider()
        content
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .panelSurface()
    } else {
      content
        .padding(Space.lg)
        .frame(maxWidth: .infinity, alignment: .leading)
        .panelSurface()
    }
  }
}

extension Panel where Trailing == EmptyView {
  public init(_ title: Text, @ViewBuilder content: () -> Content) {
    self.init(title, trailing: { EmptyView() }, content: content)
  }

  public init(@ViewBuilder content: () -> Content) {
    self.title = nil
    self.trailing = EmptyView()
    self.content = content()
  }
}

/// A divider between a table's or panel's rows.
public struct HairlineDivider: View {
  public init() {}

  public var body: some View {
    Rectangle().fill(.hairline).frame(height: Stroke.hairline)
  }
}

extension View {
  /// The panel's surface, hairline and corners, for rows or an editor that is a panel without a
  /// title bar.
  public func panelSurface() -> some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    return background(.surface, in: shape)
      .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
      .clipShape(shape)
  }
}
