import CrampetEngine
import CrampetFeatures
import CrampetWorkspace
import SwiftUI

/// The composition root: builds the `Engine`, declares the scenes and commands, and hands the live
/// services to the features (docs/adr/0014).
@main
struct CrampetApp: App {
  private let engine = Engine(configuration: EngineConfiguration())
  @State private var openCheckouts = OpenCheckouts()

  var body: some Scene {
    // First, so it's the window that opens at launch when no project window is restored.
    Window("Welcome to Crampet", id: WelcomeView.windowID) {
      WelcomeView(projects: engine)
        .environment(openCheckouts)
        .crampetAppearance()
    }
    .windowStyle(.hiddenTitleBar)
    .windowResizability(.contentSize)
    .restorationBehavior(.disabled)

    // One window per checkout (D60).
    WindowGroup(for: CheckoutReference.self) { $checkout in
      if let checkout {
        ProjectWindow(checkout: checkout, projects: engine)
          .environment(openCheckouts)
          .crampetAppearance()
      } else {
        NoCheckoutWindow()
      }
    }
    .defaultSize(width: 1200, height: 760)
    .windowToolbarStyle(.unified)
    .defaultLaunchBehavior(.suppressed)
    .commands {
      ProjectCommands()
      #if DEBUG
        SessionLogCommands()
      #endif
    }

    #if DEBUG
      // Opened by Debug > Open Session Log...: replays a session folder Engine doesn't list (a
      // copied log, a fixture, one run with --artifacts-dir).
      WindowGroup("Recorded Session", id: RecordedSessionView.windowID, for: URL.self) {
        $location in
        if let location {
          RecordedSessionView(location: location)
            .crampetAppearance()
        }
      }
      .defaultSize(width: 760, height: 640)
      .defaultLaunchBehavior(.suppressed)
    #endif

    Settings {
      SettingsView()
        .crampetAppearance()
    }
  }
}
