import CrampetDesignSystem
import CrampetProjects
import CrampetWorkspace
import SwiftUI

struct RecentProjectsPanel: View {
  let recents: RecentProjectsModel
  let isOpening: Bool
  let open: (URL) -> Void

  var body: some View {
    VStack(alignment: .leading, spacing: Space.md) {
      Text("Recent Projects").font(.headline).foregroundStyle(.ink)
      if recents.projects.isEmpty {
        ContentUnavailableView {
          Label("No Recent Projects", systemImage: "clock")
        } description: {
          Text("Projects you open or set up show here.")
        }
        .frame(maxHeight: .infinity)
      } else {
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(recents.projects, id: \.id) { project in
              RecentProjectRow(project: project) { open(project.root) }
                .disabled(isOpening)
            }
          }
        }
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
  }
}

private struct RecentProjectRow: View {
  let project: KnownProject
  let open: () -> Void
  @State private var isHovered = false

  var body: some View {
    Button(action: open) {
      HStack(spacing: Space.md) {
        Image(systemName: "shippingbox").foregroundStyle(.inkMuted)
        VStack(alignment: .leading, spacing: Space.xxs) {
          Text(project.name).foregroundStyle(.ink)
          Text(project.root.abbreviatedPath)
            .font(.caption)
            .foregroundStyle(.inkSubtle)
            .lineLimit(1)
            .truncationMode(.head)
        }
        Spacer(minLength: 0)
      }
      .padding(.horizontal, Space.md)
      .padding(.vertical, Space.sm)
      .frame(maxWidth: .infinity, alignment: .leading)
      .background(
        isHovered ? Color.raised : .clear,
        in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
      )
      .contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .onHover { isHovered = $0 }
  }
}

extension URL {
  /// The path with the home folder as `~`.
  fileprivate var abbreviatedPath: String {
    (path(percentEncoded: false) as NSString).abbreviatingWithTildeInPath
  }
}
