//
//  AppState.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import Observation

/// App-wide state shared through the environment.
@Observable
final class AppState {
  var isLoggedIn = LaunchOptions.current.skipLogin
  /// Presents the "What's new" cover (drift-interstitial only).
  var showWhatsNew = false
  /// The single-use card explainer shows on the first visit per launch.
  var hasSeenCardExplainer = false

  func completeSignIn() {
    isLoggedIn = true
    // Variant: drift-interstitial adds a "What's new" cover after sign-in.
    if LaunchOptions.current.variant == .driftInterstitial {
      showWhatsNew = true
    }
  }

  func signOut() {
    isLoggedIn = false
  }
}
