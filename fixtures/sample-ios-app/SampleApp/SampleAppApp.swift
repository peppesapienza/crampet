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

  var body: some Scene {
    WindowGroup {
      ContentView()
        .environment(appState)
    }
  }
}
