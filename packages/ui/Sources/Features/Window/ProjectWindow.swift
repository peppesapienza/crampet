import CrampetWorkspace
import Foundation
import SwiftUI

/// A checkout's window (D60): places and sessions in the sidebar, the route's screen in the
/// detail, context in the inspector.
public struct ProjectWindow: View {
  @State private var model: ProjectWindowModel
  // Data, as @SceneStorage takes no Codable values.
  @SceneStorage("route") private var storedRoute: Data?
  @SceneStorage("inspector") private var storedInspector = true
  @Environment(OpenCheckouts.self) private var openCheckouts
  @Environment(\.openWindow) private var openWindow
  @Environment(\.dismissWindow) private var dismissWindow

  public init(checkout: CheckoutReference, projects: some ProjectOpening & FlowCatalog) {
    _model = State(initialValue: ProjectWindowModel(checkout: checkout, services: projects))
  }

  public var body: some View {
    NavigationSplitView {
      ProjectSidebar(checkout: model.checkout, route: $model.route)
        // On the column it belongs to: on the split view it's ignored. Before the width, which
        // it otherwise hides from the split view.
        .toolbar(removing: .sidebarToggle)
        .navigationSplitViewColumnWidth(min: 200, ideal: 248, max: 320)
    } detail: {
      ProjectDetail(model: model)
        .inspector(isPresented: $model.isInspectorPresented) {
          WindowInspector(model: model)
            .inspectorColumnWidth(min: 240, ideal: 280, max: 400)
        }
        .toolbar { ProjectToolbar(model: model) }
        // No bar of its own: each column's background runs up under it, so the traffic lights sit
        // on the sidebar and the actions on the canvas (D56).
        .toolbarBackgroundVisibility(.hidden, for: .windowToolbar)
    }
    // The breadcrumbs show the title; it still names the window in the Window menu. View ▸ Hide
    // Sidebar (⌃⌘S) replaces the sidebar's toggle.
    .toolbar(removing: .title)
    .navigationTitle(model.route.title)
    .navigationSubtitle(model.checkout.name)
    .focusedSceneValue(model)
    .task(id: model.openAttempt) { await model.open() }
    .onAppear {
      restore()
      openCheckouts.opened(model.checkout)
      dismissWindow(id: WelcomeView.windowID)
    }
    .onWindowClose {
      if openCheckouts.closed(model.checkout) { openWindow(id: WelcomeView.windowID) }
    }
    .onChange(of: model.route) { _, route in storedRoute = try? JSONEncoder().encode(route) }
    .onChange(of: model.isInspectorPresented) { _, isPresented in storedInspector = isPresented }
  }

  private func restore() {
    if let storedRoute, let route = try? JSONDecoder().decode(Route.self, from: storedRoute) {
      model.route = route
    }
    model.isInspectorPresented = storedInspector
  }
}
