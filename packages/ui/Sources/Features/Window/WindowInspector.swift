import CrampetDesignSystem
import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// The window's context column, chosen by the route: a session's device and chosen evidence file,
/// the runs' summary, on Flows the selector debt, the agents' roles or sign-in, then the checkout.
/// A session's cost comes later.
struct WindowInspector: View {
  let model: ProjectWindowModel

  var body: some View {
    ScrollView {
      sections
        .padding(Space.lg)
    }
    // The column starts under the toolbar: the canvas runs on behind the bar, so the bar reads as
    // one across the window, as the prototype's does.
    .background(.sidebar, ignoresSafeAreaEdges: [])
    .toolbarEdge()
  }

  // Flat sections on the sidebar, as the prototype's, not a grouped form's boxes.
  private var sections: some View {
    VStack(alignment: .leading, spacing: Space.lg) {
      if case .session(let id) = model.route {
        if model.sessionTab == .evidence, let evidence = model.evidence {
          EvidenceInspectorSection(model: evidence)
        }
        DeviceSection(
          model: model, session: id,
          isOver: model.sessions.sessions.first { $0.id == id }?.state.isTerminal ?? false)
      }
      if model.route == .author, let session = model.authoring.session {
        // The device first, beside the feed it acts out; the agents' spend under it.
        DeviceSection(model: model, session: session, isOver: model.authoring.state.isOver)
        AuthoringInspectorSection(state: model.authoring.state)
      }
      if model.route == .runs {
        RunsSummarySection(sessions: model.sessions.sessions)
      }
      if model.route == .agents, let project = model.project {
        if model.agentPage == .claudeCode {
          ClaudeCodeInspectorSections(agents: project.config.agents, signIn: model.agents.state)
        } else {
          AgentsInspectorSections(agents: project.config.agents, signIn: model.agents.state)
        }
      }
      if model.route == .flows, let flows = model.flows, case .loaded = flows.phase {
        if let id = flows.openedFlow, let row = flows.row(id) {
          FlowInspectorSections(row: row)
        } else {
          FlowGradesSection(model: flows)
        }
      }
      // The checkout is the same on every route, so it comes after what the route is about.
      if model.route != .agents { checkout }
    }
  }

  private var checkout: some View {
    InspectorSection("Checkout") {
      LabeledContent("Folder") {
        CopyableValue(
          model.checkout.folder.path(percentEncoded: false),
          shown: model.checkout.folder.abbreviatingWithTildeInPath, truncation: .head)
      }
      if let project = model.project {
        LabeledContent("Project ID") { CopyableValue(project.id.description) }
      }
    }
  }
}

/// The selected session's device, live, with a way to enlarge it.
private struct DeviceSection: View {
  let model: ProjectWindowModel
  let session: SessionID
  /// There is no device to wait for.
  let isOver: Bool
  @State private var isFocusPresented = false

  /// Readable at the inspector's width (spike #134).
  private static let scale = 0.33

  var body: some View {
    InspectorSection("Device") {
      LiveDeviceMirror(
        devices: model.devices, session: session, scale: Self.scale,
        isSessionOver: isOver, isPaused: isFocusPresented
      ) {
        Button("Enlarge", systemImage: "arrow.up.left.and.arrow.down.right") {
          isFocusPresented = true
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.plain)
        .foregroundStyle(.inkMuted)
        .help("Show the device larger")
      }
      // The mirror is as tall as its screen: a phone in a narrow column would be taller than the
      // window.
      .frame(maxWidth: .infinity, maxHeight: 560)
      .sheet(isPresented: $isFocusPresented) {
        DeviceFocusView(devices: model.devices, session: session)
      }
    }
  }
}
