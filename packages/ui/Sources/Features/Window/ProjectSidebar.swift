import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// The checkout, then the project's places above its sessions, each session a `Route.session` row
/// (as Conductor lists workspaces). Flat rows on the `sidebar` token rather than the system's glass
/// list, so the sidebar reads as the content does (D56).
struct ProjectSidebar: View {
  let checkout: CheckoutReference
  @Binding var route: Route

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: Stroke.hairline) {
        CheckoutHeader(checkout: checkout)
          .padding(.bottom, Space.sm)
        ForEach(Route.places, id: \.self) { place in
          Button(place.title, systemImage: place.systemImage) { route = place }
            .buttonStyle(SidebarRowStyle(isSelected: route == place))
        }
        SidebarSectionLabel("Sessions")
        // Session rows (`SessionRow`, tagged `Route.session(id)`) replace this once Engine lists
        // a checkout's sessions.
        Text("No sessions")
          .font(.callout)
          .foregroundStyle(.inkSubtle)
          .padding(.horizontal, Space.sm)
      }
      .padding(.horizontal, Space.sm + Space.xxs)
      .padding(.bottom, Space.sm)
    }
    .scrollEdgeEffectHidden()
    .background(.sidebar)
    // Rows are buttons, so arrow keys move the selection here, as they would in a `List`.
    .focusable()
    .focusEffectDisabled()
    .onMoveCommand { direction in
      guard let index = Route.places.firstIndex(of: route) else { return }
      let next =
        switch direction {
        case .up: index - 1
        case .down: index + 1
        default: index
        }
      if Route.places.indices.contains(next) { route = Route.places[next] }
    }
  }
}

/// The window's checkout: the project switcher's place once Engine lists checkouts (#132).
private struct CheckoutHeader: View {
  let checkout: CheckoutReference

  var body: some View {
    HStack(spacing: Space.sm + Space.xxs) {
      let tile = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
      Text(checkout.name.prefix(1).uppercased())
        .font(.headline)
        .foregroundStyle(.glacier)
        .frame(width: Space.xl, height: Space.xl)
        .background(.raised, in: tile)
        .overlay { tile.strokeBorder(.hairlineStrong, lineWidth: Stroke.hairline) }
      VStack(alignment: .leading, spacing: Stroke.hairline) {
        Text(checkout.name)
          .font(.headline)
          .foregroundStyle(.ink)
        Text(checkout.folder.abbreviatingWithTildeInPath)
          .font(.caption.monospaced())
          .foregroundStyle(.inkSubtle)
          .truncationMode(.head)
      }
      .lineLimit(1)
    }
    .padding(Space.sm)
    .help(checkout.folder.path(percentEncoded: false))
  }
}

private struct SidebarSectionLabel: View {
  let title: LocalizedStringKey

  init(_ title: LocalizedStringKey) {
    self.title = title
  }

  var body: some View {
    Text(title)
      .font(.caption.weight(.medium))
      .textCase(.uppercase)
      .tracking(0.7)
      .foregroundStyle(.inkSubtle)
      .padding(.horizontal, Space.sm)
      .padding(.top, Space.md + Space.xxs)
      .padding(.bottom, Space.xs + Space.xxs)
      .accessibilityAddTraits(.isHeader)
  }
}

/// A place's row: muted until hovered, raised with a hairline when selected.
private struct SidebarRowStyle: ButtonStyle {
  let isSelected: Bool

  func makeBody(configuration: Configuration) -> some View {
    Row(isSelected: isSelected, configuration: configuration)
  }

  private struct Row: View {
    // The prototype's row: a touch taller than a regular control (28), as a source list's are.
    private static let height: CGFloat = 30

    let isSelected: Bool
    let configuration: Configuration
    @State private var isHovered = false

    var body: some View {
      let shape = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
      configuration.label
        .labelStyle(RowLabel())
        .font(.body)
        .foregroundStyle(isSelected || isHovered ? .ink : .inkMuted)
        .padding(.horizontal, Space.sm)
        .frame(maxWidth: .infinity, minHeight: Self.height, alignment: .leading)
        .background(
          isSelected || isHovered || configuration.isPressed ? .raised : .clear, in: shape
        )
        .overlay { shape.strokeBorder(isSelected ? .hairline : .clear, lineWidth: Stroke.hairline) }
        .contentShape(shape)
        .onHover { isHovered = $0 }
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
  }

  private struct RowLabel: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
      HStack(spacing: Space.sm + Stroke.hairline) {
        configuration.icon
          .frame(width: Space.lg)
        configuration.title
      }
    }
  }
}

extension URL {
  /// `~/Developer/…` rather than `/Users/name/Developer/…`.
  fileprivate var abbreviatingWithTildeInPath: String {
    (path(percentEncoded: false) as NSString).abbreviatingWithTildeInPath
  }
}
