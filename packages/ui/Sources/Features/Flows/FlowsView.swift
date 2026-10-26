import CrampetDesignSystem
import CrampetFlows
import CrampetWorkspace
import SwiftUI

/// The checkout's flows (screen 4): a table to browse, and a flow's steps and YAML to read and edit.
struct FlowsView: View {
  @Bindable var model: FlowsModel

  var body: some View {
    Group {
      switch model.phase {
      case .loading:
        ProgressView()
      case .failed(let error):
        ContentUnavailableView {
          Label("Can't Read the Flows", systemImage: "exclamationmark.triangle")
        } description: {
          ScrollView {
            Text(error.message)
              .font(.code)
              .textSelection(.enabled)
          }
          .frame(maxHeight: 200)
        } actions: {
          Button("Try Again") { Task { await model.load() } }
            .buttonStyle(.crampet(.secondary))
        }
      case .loaded:
        // In place rather than pushed: a pushed page gets the system's glass back button and its
        // own background, and loses the breadcrumbs (D56). The breadcrumbs lead back.
        if let id = model.openedFlow, let row = model.row(id), let editor = model.editor(for: id) {
          FlowDetailView(row: row, editor: editor)
            .onExitCommand { model.openedFlow = nil }
        } else {
          FlowTable(model: model)
        }
      }
    }
    .task { await model.load() }
  }
}
