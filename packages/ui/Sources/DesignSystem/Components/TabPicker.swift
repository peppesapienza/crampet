import SwiftUI

/// Tabs as a flat segmented control: the selected tab raised with a strong hairline, on a surface
/// group. The system's segmented picker draws in glass, which reads as a second design (D56).
public struct TabPicker<Value: Hashable>: View {
  @Binding private var selection: Value
  private let tabs: [(value: Value, title: LocalizedStringKey)]

  public init(selection: Binding<Value>, tabs: [(value: Value, title: LocalizedStringKey)]) {
    _selection = selection
    self.tabs = tabs
  }

  public var body: some View {
    let group = RoundedRectangle(cornerRadius: Radius.group, style: .continuous)
    HStack(spacing: Space.xxs) {
      ForEach(tabs.indices, id: \.self) { index in
        let tab = tabs[index]
        let isSelected = tab.value == selection
        let shape = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
        Button {
          selection = tab.value
        } label: {
          Text(tab.title)
            .font(.callout)
            .foregroundStyle(isSelected ? .ink : .inkMuted)
            .padding(.horizontal, Space.md)
            .padding(.vertical, Space.xs)
            .background(isSelected ? Color.raised : .clear, in: shape)
            .overlay {
              if isSelected { shape.strokeBorder(.hairlineStrong, lineWidth: Stroke.hairline) }
            }
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
      }
    }
    .padding(Space.xxs)
    .background(.surface, in: group)
    .overlay { group.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
  }
}
