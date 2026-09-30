//
//  CardExplainerView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// One-time explainer over the single-use card screen (the flow marks this step optional).
struct CardExplainerView: View {
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    VStack(spacing: 24) {
      Text("Single-use cards expire after one purchase")
        .font(.title3.bold())
        .multilineTextAlignment(.center)
      // Deliberately no accessibilityIdentifier: found by role + label only.
      Button("Got it") {
        dismiss()
      }
      .buttonStyle(.borderedProminent)
      .controlSize(.large)
    }
    .padding()
    .presentationDetents([.medium])
    .interactiveDismissDisabled()
  }
}
