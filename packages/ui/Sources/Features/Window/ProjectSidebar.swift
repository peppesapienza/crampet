import AppKit
import CrampetDesignSystem
import CrampetProjects
import CrampetWorkspace
import SwiftUI

/// The checkout, then the project's places above its sessions, each session a `Route.session` row
/// (as Conductor lists workspaces). Flat rows on the `sidebar` token rather than the system's glass
/// list, so the sidebar reads as the content does (D56).
struct ProjectSidebar: View {
  @Bindable var model: ProjectWindowModel
  @Environment(\.scenePhase) private var scenePhase

  var body: some View {
    VStack(spacing: 0) {
      ScrollView {
        VStack(alignment: .leading, spacing: Stroke.hairline) {
          CheckoutHeader(checkout: model.checkout)
          CommandSearchField()
            .padding(.bottom, Space.sm)
          ForEach(Route.places, id: \.self) { place in
            Button {
              model.route = place
            } label: {
              HStack(spacing: Space.sm) {
                Label(place.title, systemImage: place.systemImage)
                Spacer(minLength: Space.sm)
                if let count = count(of: place) {
                  Text("\(count)")
                    .font(.caption)
                    .foregroundStyle(.inkSubtle)
                    .monospacedDigit()
                }
              }
            }
            .buttonStyle(SidebarRowStyle(isSelected: model.route == place))
          }
          HStack {
            SidebarSectionLabel("Sessions")
            Spacer()
            // Disabled until the app can start authoring and run sessions (#41, #43).
            Button("New Session", systemImage: "plus") {}
              .labelStyle(.iconOnly)
              .buttonStyle(.plain)
              .imageScale(.small)
              .foregroundStyle(.inkSubtle)
              .padding(.top, Space.md + Space.xxs)
              .padding(.bottom, Space.xs + Space.xxs)
              .padding(.trailing, Space.sm)
              .disabled(true)
          }
          if let failure = model.sessions.failure {
            Text("Can't list sessions: \(failure.message)")
              .font(.callout)
              .foregroundStyle(.inkSubtle)
              .padding(.horizontal, Space.sm)
          } else if model.sessions.sessions.isEmpty {
            Text("No sessions")
              .font(.callout)
              .foregroundStyle(.inkSubtle)
              .padding(.horizontal, Space.sm)
          }
          ForEach(model.sessions.sessions) { session in
            let place = Route.session(session.id)
            Button(session.title, systemImage: session.systemImage) { model.route = place }
              .buttonStyle(SidebarRowStyle(isSelected: model.route == place))
          }
        }
        .padding(.horizontal, Space.sm + Space.xxs)
        .padding(.bottom, Space.sm)
      }
      .scrollEdgeEffectHidden()
      // Rows are buttons, so arrow keys move the selection here, as they would in a `List`.
      .focusable()
      .focusEffectDisabled()
      .onMoveCommand { direction in
        guard let index = Route.places.firstIndex(of: model.route) else { return }
        let next =
          switch direction {
          case .up: index - 1
          case .down: index + 1
          default: index
          }
        if Route.places.indices.contains(next) { model.route = Route.places[next] }
      }
      if let project = model.project {
        SidebarFooter(device: project.config.device.ios)
      }
    }
    .background(.sidebar)
    // The window opens the list; coming back to it is when a run from the CLI may have started.
    .task(id: scenePhase) { if scenePhase == .active { await model.sessions.refresh() } }
  }

  /// A place's count, as the prototype shows it: the flows, the environments; none while unknown
  /// or zero.
  private func count(of place: Route) -> Int? {
    let count: Int? =
      switch place {
      case .flows: model.flows.flatMap { if case .loaded = $0.phase { $0.rows.count } else { nil } }
      case .environments: model.project?.config.environments.count
      default: nil
      }
    return count == 0 ? nil : count
  }
}

/// The device runs use, and Settings. The doctor's verdict ("Ready to run") joins it once the
/// window can ask for it.
private struct SidebarFooter: View {
  let device: ProjectConfig.IOSDevice?

  var body: some View {
    VStack(spacing: 0) {
      Rectangle().fill(.hairline).frame(height: Stroke.hairline)
      HStack(spacing: Space.sm + Space.xxs) {
        Image(systemName: "iphone")
          .foregroundStyle(.inkMuted)
          .frame(width: Space.lg)
        VStack(alignment: .leading, spacing: Stroke.hairline) {
          Text(device?.model ?? "No device").foregroundStyle(.inkMuted)
          Text(device?.runtime.map { "iOS \($0)" } ?? "Newest iOS")
            .font(.caption)
            .foregroundStyle(.inkSubtle)
        }
        .font(.callout)
        .lineLimit(1)
        Spacer(minLength: Space.sm)
        SettingsLink {
          Label("Settings", systemImage: "gearshape")
        }
        .buttonStyle(.crampet(.ghost, iconOnly: true))
        .help("Settings (⌘,)")
      }
      .padding(.horizontal, Space.md)
      .padding(.vertical, Space.sm + Space.xxs)
    }
  }
}

/// The window's checkout: the project switcher's place once Engine lists checkouts (#132).
private struct CheckoutHeader: View {
  let checkout: CheckoutReference
  @State private var isFolderHovered = false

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
        Button(action: showInFinder) {
          Text(checkout.folder.abbreviatingWithTildeInPath)
            .font(.caption.monospaced())
            .foregroundStyle(isFolderHovered ? .inkMuted : .inkSubtle)
            .underline(isFolderHovered)
            .truncationMode(.head)
        }
        .buttonStyle(.plain)
        .onHover { isFolderHovered = $0 }
        .help("Show \(checkout.folder.path(percentEncoded: false)) in Finder")
      }
      .lineLimit(1)
    }
    .padding(Space.sm)
    .contextMenu {
      Button("Show in Finder", systemImage: "folder", action: showInFinder)
      Button("Copy Path", systemImage: "doc.on.doc") {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(
          checkout.folder.path(percentEncoded: false), forType: .string)
      }
    }
  }

  private func showInFinder() {
    NSWorkspace.shared.open(checkout.folder)
  }
}

/// The command palette's way in, as a search field. Disabled until the palette exists.
private struct CommandSearchField: View {
  /// As tall as a sidebar row, as the prototype draws it.
  private static let height: CGFloat = 30

  var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
    Button {
    } label: {
      HStack(spacing: Space.sm) {
        Image(systemName: "magnifyingglass").imageScale(.small)
        Text("Search or run a command")
          .lineLimit(1)
          .truncationMode(.tail)
          .layoutPriority(1)
        Spacer(minLength: Space.sm)
        KeyHint(KeyboardShortcut("k"))
          .fixedSize()
      }
      .font(.callout)
      .foregroundStyle(.inkSubtle)
      .padding(.horizontal, Space.sm)
      .frame(maxWidth: .infinity, minHeight: Self.height)
      .background(.canvas, in: shape)
      .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
    }
    .buttonStyle(.plain)
    .disabled(true)
    .help("The command palette is coming")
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
  var abbreviatingWithTildeInPath: String {
    (path(percentEncoded: false) as NSString).abbreviatingWithTildeInPath
  }
}
