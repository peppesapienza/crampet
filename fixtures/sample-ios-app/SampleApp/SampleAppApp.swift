//
//  SampleAppApp.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import OSLog
import SwiftUI

@main
struct SampleAppApp: App {
  @State private var appState = AppState()

  init() {
    let options = LaunchOptions.current
    if options.disableAnimations {
      UIView.setAnimationsEnabled(false)
    }
    // An app log line of its own, for the device layer's log collection to find.
    Logger(subsystem: "dev.crampet.fixtures.sampleapp", category: "app")
      .notice("Launched variant=\(options.variant.rawValue, privacy: .public)")
  }

  var body: some Scene {
    WindowGroup {
      ContentView()
        .environment(appState)
    }
  }
}
