import CrampetDesignSystem
import SwiftUI

/// A flow's tag, quiet unless it's the table's filter.
struct TagChip: View {
  private let tag: String
  private let isSelected: Bool

  init(_ tag: String, isSelected: Bool = false) {
    self.tag = tag
    self.isSelected = isSelected
  }

  var body: some View {
    Text(tag)
      .font(.caption)
      .foregroundStyle(isSelected ? .canvas : .inkMuted)
      .padding(.horizontal, Space.sm)
      .padding(.vertical, Space.xxs)
      .background(
        isSelected ? .glacier : .raised,
        in: RoundedRectangle(cornerRadius: Radius.badge, style: .continuous))
  }
}
