//
//  WelcomeView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// Steps pushed on the signed-out navigation stack.
enum AuthStep: Hashable {
  case signIn
  case otp
}

struct WelcomeView: View {
  @Environment(AppState.self) private var appState
  @State private var path: [AuthStep] = []

  var body: some View {
    NavigationStack(path: $path) {
      VStack(spacing: 32) {
        Text("Crampet Sample")
          .font(.largeTitle.bold())
        Button("Sign in") {
          path.append(.signIn)
        }
        .buttonStyle(.borderedProminent)
        .controlSize(.large)
        // Variant: drift-renamed-ids renames welcome.signIn to welcome.login.
        .accessibilityIdentifier(
          LaunchOptions.current.variant == .driftRenamedIds ? "welcome.login" : "welcome.signIn")
      }
      .navigationDestination(for: AuthStep.self) { step in
        switch step {
        case .signIn:
          SignInView {
            if LaunchOptions.current.testMode {
              appState.completeSignIn()
            } else {
              path.append(.otp)
            }
          }
        case .otp:
          OTPView {
            appState.completeSignIn()
          }
        }
      }
    }
  }
}
