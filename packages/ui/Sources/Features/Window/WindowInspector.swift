import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// The window's context column: later the live device, a step's evidence, a session's cost, chosen
/// by the route. For now, the checkout, and on Flows the selector debt.
struct WindowInspector: View {
  let model: ProjectWindowModel

  var body: some View {
    Form {
      Section("Checkout") {
        LabeledContent("Folder") {
          CopyableValue(
            model.checkout.folder.path(percentEncoded: false),
            shown: model.checkout.folder.abbreviatingWithTildeInPath, truncation: .head)
        }
        if let project = model.project {
          LabeledContent("Project ID") { CopyableValue(project.id.description) }
        }
      }
      if model.route == .flows, let flows = model.flows, case .loaded = flows.phase {
        if let id = flows.openedFlow, let row = flows.row(id) {
          FlowInspectorSections(row: row)
        } else {
          FlowGradesSection(model: flows)
        }
      }
    }
    .formStyle(.grouped)
    .scrollContentBackground(.hidden)
    .background(.sidebar)
  }
}
