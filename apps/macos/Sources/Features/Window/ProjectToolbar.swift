import CrampetWorkspace
import SwiftUI

/// The unified, system-drawn toolbar (D56). The environment and device pickers join it with Runs.
struct ProjectToolbar: ToolbarContent {
  let model: ProjectWindowModel

  var body: some ToolbarContent {
    ToolbarItemGroup(placement: .primaryAction) {
      // Disabled until authoring and run sessions reach the app (#41, #43).
      Button("New Flow", systemImage: "sparkles") {}
        .disabled(true)
      Button("Run", systemImage: "play.fill") {}
        .disabled(true)
    }
    ToolbarSpacer(.fixed, placement: .primaryAction)
    ToolbarItem(placement: .primaryAction) {
      Button("Inspector", systemImage: "sidebar.trailing") { model.toggleInspector() }
        .help("Show or hide the inspector (⌥⌘I)")
    }
  }
}
