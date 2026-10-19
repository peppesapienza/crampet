import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// The project's places above its sessions, each session a `Route.session` row (as Conductor
/// lists workspaces).
struct ProjectSidebar: View {
  @Binding var route: Route

  var body: some View {
    List(selection: selection) {
      Section {
        ForEach(Route.places, id: \.self) { place in
          Label(place.title, systemImage: place.systemImage)
            .tag(place)
        }
      }
      Section("Sessions") {
        // Session rows (`SessionRow`, tagged `Route.session(id)`) replace this once Engine lists
        // a checkout's sessions.
        Text("No sessions")
          .foregroundStyle(.inkSubtle)
          .selectionDisabled()
      }
    }
    .listStyle(.sidebar)
  }

  /// `List` selects optionally; a window always shows a route.
  private var selection: Binding<Route?> {
    Binding(get: { route }, set: { if let selected = $0 { route = selected } })
  }
}
