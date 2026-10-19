import AppKit
import SwiftUI

/// Debug ▸ Open Session Log…: reopens a session from its event log (#39), from any session folder
/// on disk (`.crampet/sessions/<id>/`, or a fixture's).
public struct SessionLogCommands: Commands {
  @Environment(\.openWindow) private var openWindow

  public init() {}

  public var body: some Commands {
    CommandMenu("Debug") {
      Button("Open Session Log…") {
        if let location = chooseLog() {
          openWindow(id: RecordedSessionView.windowID, value: location)
        }
      }
    }
  }

  private func chooseLog() -> URL? {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = true
    panel.message = "Choose a session folder, or the events.ndjson in one."
    panel.prompt = "Open"
    return panel.runModal() == .OK ? panel.url : nil
  }
}
