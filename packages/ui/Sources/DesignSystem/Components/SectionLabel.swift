import SwiftUI

/// The uppercase caption over a group of rows, in the sidebar and the inspector alike, as the
/// prototype's `ititle`.
public struct SectionLabel: View {
  private let title: LocalizedStringKey

  public init(_ title: LocalizedStringKey) {
    self.title = title
  }

  public var body: some View {
    Text(title)
      .font(.caption.weight(.medium))
      .textCase(.uppercase)
      .tracking(0.7)
      .foregroundStyle(.inkSubtle)
      .accessibilityAddTraits(.isHeader)
  }
}
