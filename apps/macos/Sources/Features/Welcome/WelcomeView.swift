import AppKit
import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// The Welcome window: open a project. Recent projects, init and doctor join it (#40).
public struct WelcomeView: View {
  public static let windowID = "welcome"
  private static let iconSize: CGFloat = 96

  @State private var model: OpenProjectModel
  @Environment(\.openWindow) private var openWindow

  public init(projects: some ProjectOpening) {
    _model = State(initialValue: OpenProjectModel(projects: projects))
  }

  public var body: some View {
    VStack(spacing: Space.md) {
      Image(nsImage: NSApplication.shared.applicationIconImage)
        .resizable()
        .frame(width: Self.iconSize, height: Self.iconSize)
      Text("Crampet")
        .font(.largeTitle.weight(.semibold))
        .foregroundStyle(.ink)
      Text("Deterministic, self-healing e2e tests for iOS apps.")
        .foregroundStyle(.inkMuted)
      Button("Open Project…", systemImage: "folder", action: chooseFolder)
        .buttonStyle(.crampet(.primary))
        .keyboardShortcut("o")
        .disabled(model.isOpening)
        .padding(.top, Space.md)
    }
    .padding(Space.xxl)
    .frame(width: 480, height: 360)
    .background(.canvas)
    .alert(
      "Can't Open This Folder", isPresented: isShowingFailure, presenting: model.failure
    ) { _ in
      Button("OK") {}
    } message: { failure in
      Text(failure.hint.map { "\(failure.message)\n\n\($0)" } ?? failure.message)
    }
  }

  private var isShowingFailure: Binding<Bool> {
    Binding(get: { model.failure != nil }, set: { if !$0 { model.failure = nil } })
  }

  private func chooseFolder() {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.message = "Choose a folder with a .crampet/crampet.yaml, or one inside it."
    panel.prompt = "Open"
    guard panel.runModal() == .OK, let folder = panel.url else { return }
    // A button's action is synchronous, and the window opens only once the project has read. The
    // Welcome window stays open meanwhile (the button is disabled), so there's nothing to cancel.
    Task {
      if let checkout = await model.checkout(at: folder) {
        openWindow(value: checkout)
      }
    }
  }
}
