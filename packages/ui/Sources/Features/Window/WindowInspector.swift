import CrampetDesignSystem
import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// The window's context column, chosen by the route: a session's device and chosen evidence file,
/// the runs' summary, the checkout, and on Flows the selector debt. A session's cost comes later.
struct WindowInspector: View {
  let model: ProjectWindowModel

  var body: some View {
    Form {
      if case .session(let id) = model.route {
        if model.sessionTab == .evidence, let evidence = model.evidence {
          EvidenceInspectorSection(model: evidence)
        }
        DeviceSection(model: model, session: id)
      }
      if model.route == .runs {
        RunsSummarySection(sessions: model.sessions.sessions)
      }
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

/// The selected session's device, live, with a way to enlarge it.
private struct DeviceSection: View {
  let model: ProjectWindowModel
  let session: SessionID
  @State private var isFocusPresented = false

  /// Readable at the inspector's width (spike #134).
  private static let scale = 0.33

  var body: some View {
    Section("Device") {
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

  private var isOver: Bool {
    model.sessions.sessions.first { $0.id == session }?.state.isTerminal ?? false
  }
}
