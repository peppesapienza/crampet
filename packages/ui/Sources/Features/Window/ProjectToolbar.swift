import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// The unified toolbar, drawn flat: breadcrumbs in place of the title and Crampet's buttons without
/// the system's glass (D56), then the environment and device a run takes and Run.
struct ProjectToolbar: ToolbarContent {
  let model: ProjectWindowModel

  private var openedFlow: FlowRow? {
    guard model.route == .flows, let flows = model.flows, let id = flows.openedFlow else {
      return nil
    }
    return flows.row(id)
  }

  var body: some ToolbarContent {
    ToolbarItem(placement: .navigation) {
      HStack(spacing: Space.sm) {
        Text(model.checkout.name)
          .foregroundStyle(.inkSubtle)
        Image(systemName: "chevron.right")
          .imageScale(.small)
          .foregroundStyle(.inkSubtle)
        if let flow = openedFlow {
          // The way back from a flow, as the page has no back button.
          Button(model.route.title) { model.flows?.openedFlow = nil }
            .buttonStyle(.plain)
            .foregroundStyle(.inkSubtle)
            .help("Back to the flows (Esc)")
          Image(systemName: "chevron.right")
            .imageScale(.small)
            .foregroundStyle(.inkSubtle)
          Text(flow.flow.name)
            .fontWeight(.semibold)
            .foregroundStyle(.ink)
        } else if model.route == .agents, let page = model.agentPage {
          Button(model.route.title) { model.agentPage = nil }
            .buttonStyle(.plain)
            .foregroundStyle(.inkSubtle)
            .help("Back to the agents (Esc)")
          Image(systemName: "chevron.right")
            .imageScale(.small)
            .foregroundStyle(.inkSubtle)
          Text(page.title)
            .fontWeight(.semibold)
            .foregroundStyle(.ink)
        } else if case .session(let id) = model.route {
          // A session is one of the project's runs, as the prototype's crumbs say.
          Button(Route.runs.title) { model.route = .runs }
            .buttonStyle(.plain)
            .foregroundStyle(.inkSubtle)
          Image(systemName: "chevron.right")
            .imageScale(.small)
            .foregroundStyle(.inkSubtle)
          Text(model.sessions.sessions.first { $0.id == id }?.title ?? "Session")
            .fontWeight(.semibold)
            .foregroundStyle(.ink)
        } else {
          Text(model.route.title)
            .fontWeight(.semibold)
            .foregroundStyle(.ink)
        }
      }
      .font(.body)
      .lineLimit(1)
      .padding(.horizontal, Space.sm)
    }
    .sharedBackgroundVisibility(.hidden)
    // Without the title, nothing else pushes the actions to the trailing edge.
    ToolbarSpacer(.flexible)

    ToolbarItem(placement: .primaryAction) {
      EnvironmentPicker(setup: model.runSetup)
    }
    .sharedBackgroundVisibility(.hidden)
    ToolbarItem(placement: .primaryAction) {
      DevicePicker(setup: model.runSetup)
    }
    .sharedBackgroundVisibility(.hidden)
    ToolbarItem(placement: .primaryAction) {
      Button("New Flow", systemImage: "sparkles") { model.newFlow() }
        .buttonStyle(.crampet(.secondary))
        .disabled(model.project == nil)
        .help("Author a flow from a journey in words (⌘N)")
    }
    .sharedBackgroundVisibility(.hidden)
    ToolbarItem(placement: .primaryAction) {
      Button {
        // The button's action is synchronous, and the run goes on after it returns.
        Task { await model.startRun() }
      } label: {
        // One view: the style's modifiers would otherwise apply to each, as two buttons.
        HStack(spacing: Space.sm) {
          Label("Run", systemImage: "play.fill")
          KeyHint(KeyboardShortcut("r"))
        }
      }
      .buttonStyle(.crampet(.primary))
      .disabled(model.project == nil || model.runSetup.isStarting)
      .help("Run every flow in this environment on this device")
    }
    .sharedBackgroundVisibility(.hidden)
    ToolbarItem(placement: .primaryAction) {
      Button("Inspector", systemImage: "sidebar.trailing") { model.toggleInspector() }
        .buttonStyle(.crampet(.ghost, iconOnly: true))
        .help("Show or hide the inspector (⌥⌘I)")
    }
    .sharedBackgroundVisibility(.hidden)
  }
}
