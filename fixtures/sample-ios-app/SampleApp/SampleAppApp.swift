//
//  SampleAppApp.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

@main
struct SampleAppApp: App {
  @State private var appState = AppState()

  init() {
    if LaunchOptions.current.disableAnimations {
      UIView.setAnimationsEnabled(false)
    }
  }

  var body: some Scene {
    WindowGroup {
      ContentView()
        .environment(appState)
    }
  }
}
