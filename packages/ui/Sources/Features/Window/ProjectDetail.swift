import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// The route's screen, in its own stack (Flows → flow → step), once the checkout is open.
struct ProjectDetail: View {
  @Bindable var model: ProjectWindowModel

  var body: some View {
    NavigationStack {
      switch model.phase {
      case .opening:
        ProgressView()
      case .failed(let error):
        ContentUnavailableView {
          Label("Can't Open \(model.checkout.name)", systemImage: "exclamationmark.triangle")
        } description: {
          Text(error.message)
        } actions: {
          Button("Try Again") { model.retry() }
            .buttonStyle(.crampet(.secondary))
        }
      case .opened:
        screen
      }
    }
    // Native chrome, flat content (D56): the detail sits on the canvas.
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(.canvas)
    // The toolbar's edge, which a hidden toolbar background doesn't draw.
    .overlay(alignment: .top) {
      Rectangle().fill(.hairline).frame(height: Stroke.hairline)
    }
    .runStartFailure(model.runSetup)
  }

  @ViewBuilder private var screen: some View {
    switch model.route {
    case .overview: OverviewView(checkout: model.checkout)
    case .flows:
      if let flows = model.flows { FlowsView(model: flows) }
    case .runs: RunsView(model: model)
    case .healInbox: HealInboxView()
    case .environments: EnvironmentsView()
    case .agents: AgentsView(model: model)
    case .session(let id):
      SessionDetail(
        id: id, events: model.sessionEvents, evidence: model.evidence, tab: $model.sessionTab,
        cancel: model.canCancel
          ? {
            // A button's action is synchronous, and stopping the session takes a while.
            Task { await model.cancelRun() }
          } : nil,
        phaseChanged: {
          // The callback is synchronous, and the list's read is not.
          Task { await model.sessions.refresh() }
        }
      )
      // Another session starts from an empty state.
      .id(id)
    }
  }
}
