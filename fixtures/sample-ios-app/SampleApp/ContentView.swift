//
//  ContentView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// Root: the Welcome flow when signed out, the main tabs when signed in.
struct ContentView: View {
  @Environment(AppState.self) private var appState

  var body: some View {
    @Bindable var appState = appState
    Group {
      if appState.isLoggedIn {
        MainTabView()
      } else {
        WelcomeView()
      }
    }
    .fullScreenCover(isPresented: $appState.showWhatsNew) {
      WhatsNewView()
    }
  }
}

#Preview {
  ContentView()
    .environment(AppState())
}
