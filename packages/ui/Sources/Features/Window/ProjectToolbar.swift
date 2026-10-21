import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// The unified toolbar, drawn flat: breadcrumbs in place of the title and Crampet's buttons without
/// the system's glass (D56). The environment and device pickers join it with Runs.
struct ProjectToolbar: ToolbarContent {
  let model: ProjectWindowModel

  var body: some ToolbarContent {
    ToolbarItem(placement: .navigation) {
      HStack(spacing: Space.sm) {
        Text(model.checkout.name)
          .foregroundStyle(.inkSubtle)
        Image(systemName: "chevron.right")
          .imageScale(.small)
          .foregroundStyle(.inkSubtle)
        Text(model.route.title)
          .fontWeight(.semibold)
          .foregroundStyle(.ink)
      }
      .font(.body)
      .lineLimit(1)
      .padding(.horizontal, Space.sm)
    }
    .sharedBackgroundVisibility(.hidden)
    // Without the title, nothing else pushes the actions to the trailing edge.
    ToolbarSpacer(.flexible)

    // Disabled until authoring and run sessions reach the app (#41, #43).
    ToolbarItem(placement: .primaryAction) {
      Button("New Flow", systemImage: "sparkles") {}
        .buttonStyle(.crampet(.secondary))
        .disabled(true)
    }
    .sharedBackgroundVisibility(.hidden)
    ToolbarItem(placement: .primaryAction) {
      Button {
      } label: {
        // One view: the style's modifiers would otherwise apply to each, as two buttons.
        HStack(spacing: Space.xs + Space.xxs) {
          Label("Run", systemImage: "play.fill")
          KeyHint(KeyboardShortcut("r"))
        }
      }
      .buttonStyle(.crampet(.primary))
      .disabled(true)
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
