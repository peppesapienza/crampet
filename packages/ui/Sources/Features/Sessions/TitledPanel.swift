import CrampetDesignSystem
import SwiftUI

/// A panel with a title bar, as the prototype's `panel-h` over its rows.
struct TitledPanel<Trailing: View, Content: View>: View {
  let title: Text
  @ViewBuilder let trailing: Trailing
  @ViewBuilder let content: Content

  var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    VStack(spacing: 0) {
      HStack(spacing: Space.sm) {
        title.font(.callout.weight(.semibold)).foregroundStyle(.ink)
        Spacer(minLength: Space.sm)
        trailing.font(.callout).foregroundStyle(.inkSubtle)
      }
      .lineLimit(1)
      .padding(.horizontal, Space.md + Space.xxs)
      .padding(.vertical, Space.sm + Space.xxs)
      Rectangle().fill(.hairline).frame(height: Stroke.hairline)
      content
    }
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(.surface, in: shape)
    .clipShape(shape)
    .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
  }
}
