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

  public init(checkout: CheckoutReference, projects: some ProjectOpening) {
    _model = State(initialValue: ProjectWindowModel(checkout: checkout, projects: projects))
  }

  public var body: some View {
    NavigationSplitView {
      ProjectSidebar(route: $model.route)
        .navigationSplitViewColumnWidth(min: 200, ideal: 240, max: 320)
    } detail: {
      ProjectDetail(model: model)
        .inspector(isPresented: $model.isInspectorPresented) {
          WindowInspector(model: model)
            .inspectorColumnWidth(min: 240, ideal: 280, max: 400)
        }
        .toolbar { ProjectToolbar(model: model) }
    }
    .navigationTitle(model.route.title)
    .navigationSubtitle(model.checkout.name)
    .focusedSceneValue(model)
    .task { await model.open() }
    .onAppear {
      restore()
      openCheckouts.opened(model.checkout)
      dismissWindow(id: WelcomeView.windowID)
    }
    .onDisappear {
      openCheckouts.closed(model.checkout)
      if openCheckouts.isEmpty { openWindow(id: WelcomeView.windowID) }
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
