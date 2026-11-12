import CrampetWorkspace
import SwiftUI

/// The menu bar's commands, acting on the focused project window. The menu is built once, so
/// titles don't follow state (docs/09-macos-app.md, SwiftUI notes).
public struct ProjectCommands: Commands {
  @FocusedValue(ProjectWindowModel.self) private var window

  public init() {}

  public var body: some Commands {
    SidebarCommands()
    // Replaces New Window: a project window only opens for a checkout (D60).
    CommandGroup(replacing: .newItem) {
      Button("New Flow") { window?.newFlow() }
        .keyboardShortcut("n")
        .disabled(window?.project == nil)
    }
    CommandGroup(after: .sidebar) {
      Button("Toggle Inspector") { window?.toggleInspector() }
        .keyboardShortcut("i", modifiers: [.command, .option])
        .disabled(window == nil)
      Divider()
      Button("Command Palette…") {}
        .keyboardShortcut("k")
        .disabled(true)
    }
    CommandMenu("Run") {
      Button("Run") {
        // A menu action is synchronous, and the run goes on after it returns.
        Task { await window?.startRun() }
      }
      .keyboardShortcut("r")
      .disabled(window?.project == nil)
      Button("Cancel Session") {
        // A menu action is synchronous, and stopping the session takes a while.
        Task { await window?.cancelRun() }
      }
      .keyboardShortcut(".")
      .disabled(window?.canCancel != true)
    }
  }
}
