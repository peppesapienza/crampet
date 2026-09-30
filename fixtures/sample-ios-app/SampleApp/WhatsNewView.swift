//
//  WhatsNewView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// Full-screen interstitial shown after sign-in in the drift-interstitial variant.
struct WhatsNewView: View {
  @Environment(AppState.self) private var appState

  var body: some View {
    VStack(spacing: 24) {
      Text("What's new")
        .font(.largeTitle.bold())
      Text("Single-use cards are now available in the Pay tab.")
        .multilineTextAlignment(.center)
      Button("Continue") {
        appState.showWhatsNew = false
      }
      .buttonStyle(.borderedProminent)
      .controlSize(.large)
      .accessibilityIdentifier("whatsnew.continue")
    }
    .padding()
  }
}
