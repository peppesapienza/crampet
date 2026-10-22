import AppKit

@MainActor
enum FolderPanel {
  static func choose(message: String, prompt: String) -> URL? {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.message = message
    panel.prompt = prompt
    return panel.runModal() == .OK ? panel.url : nil
  }
}
