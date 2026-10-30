import AppKit

@MainActor
enum FolderPanel {
  static func choose(
    message: String, prompt: String, in directory: URL? = nil, showingHiddenFiles: Bool = false,
    creatingDirectories: Bool = false
  ) -> URL? {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.canCreateDirectories = creatingDirectories
    panel.directoryURL = directory
    panel.showsHiddenFiles = showingHiddenFiles
    panel.message = message
    panel.prompt = prompt
    return panel.runModal() == .OK ? panel.url : nil
  }
}
