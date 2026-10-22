import AppKit
import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// The Welcome window, the Projects screen (docs/09-macos-app.md, Screens): open a recent project
/// or another folder, set a folder up as a project, and see whether this Mac is ready.
public struct WelcomeView: View {
  public static let windowID = "welcome"
  private static let iconSize: CGFloat = 56

  @State private var opening: OpenProjectModel
  @State private var recents: RecentProjectsModel
  @State private var doctor: DoctorModel
  @State private var initializing: InitProjectModel?
  private let initializer: any ProjectInitializing
  @Environment(\.openWindow) private var openWindow

  public init(
    projects: some ProjectOpening & ProjectInitializing & RecentProjectListing & Doctoring
  ) {
    _opening = State(initialValue: OpenProjectModel(projects: projects))
    _recents = State(initialValue: RecentProjectsModel(recents: projects))
    _doctor = State(initialValue: DoctorModel(doctor: projects))
    initializer = projects
  }

  public var body: some View {
    VStack(alignment: .leading, spacing: Space.xl) {
      header
      HStack(alignment: .top, spacing: Space.lg) {
        RecentProjectsPanel(recents: recents, isOpening: opening.isOpening, open: open)
        DoctorPanel(doctor: doctor)
      }
    }
    .padding(Space.xl)
    .frame(width: 800, height: 520, alignment: .top)
    .background(.canvas)
    .task { await recents.load() }
    .task { await doctor.checkIfNeeded() }
    .sheet(item: $initializing) { wizard in
      InitProjectSheet(model: wizard) { checkout in
        initializing = nil
        openWindow(value: checkout)
      }
    }
    .alert(
      "Can't Open This Folder", isPresented: isShowingFailure, presenting: opening.failure
    ) { _ in
      Button("OK") {}
    } message: { failure in
      Text(failure.hint.map { "\(failure.message)\n\n\($0)" } ?? failure.message)
    }
  }

  private var header: some View {
    HStack(spacing: Space.lg) {
      Image(nsImage: NSApplication.shared.applicationIconImage)
        .resizable()
        .frame(width: Self.iconSize, height: Self.iconSize)
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text("Crampet")
          .font(.largeTitle.weight(.semibold))
          .foregroundStyle(.ink)
        Text("Deterministic, self-healing e2e tests for iOS apps.")
          .foregroundStyle(.inkMuted)
      }
      Spacer()
      Button("Set Up Project…", systemImage: "plus.square.dashed", action: chooseFolderToSetUp)
        .buttonStyle(.crampet(.secondary))
        .disabled(opening.isOpening)
      Button("Open Project…", systemImage: "folder", action: chooseFolderToOpen)
        .buttonStyle(.crampet(.primary))
        .keyboardShortcut("o")
        .disabled(opening.isOpening)
    }
    .controlSize(.large)
  }

  private var isShowingFailure: Binding<Bool> {
    Binding(get: { opening.failure != nil }, set: { if !$0 { opening.failure = nil } })
  }

  private func chooseFolderToOpen() {
    guard
      let folder = FolderPanel.choose(
        message: "Choose a folder with a .crampet/crampet.yaml, or one inside it.", prompt: "Open")
    else { return }
    open(folder)
  }

  private func chooseFolderToSetUp() {
    guard
      let folder = FolderPanel.choose(
        message: "Choose the app's folder, the one with its .xcodeproj or .xcworkspace.",
        prompt: "Set Up")
    else { return }
    initializing = InitProjectModel(folder: folder, projects: initializer)
  }

  private func open(_ folder: URL) {
    // A button's action is synchronous, and the window opens only once the project has read. The
    // Welcome window stays open meanwhile (the buttons are disabled), so there's nothing to cancel.
    Task {
      if let checkout = await opening.checkout(at: folder) {
        openWindow(value: checkout)
      }
    }
  }
}
