//
//  SignInView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// Any non-empty email and password succeed after a fake 1 s delay.
struct SignInView: View {
  let onSignedIn: () -> Void

  @State private var email = ""
  @State private var password = ""
  @State private var isSubmitting = false

  var body: some View {
    VStack(spacing: 16) {
      TextField("Email", text: $email)
        .keyboardType(.emailAddress)
        .textInputAutocapitalization(.never)
        .autocorrectionDisabled()
        .accessibilityIdentifier("signIn.email")
      SecureField("Password", text: $password)
        .accessibilityIdentifier("signIn.password")
      if isSubmitting {
        ProgressView()
      }
      // Deliberately no accessibilityIdentifier: found by role + label only.
      Button("Continue") {
        submit()
      }
      .buttonStyle(.borderedProminent)
      .disabled(email.isEmpty || password.isEmpty || isSubmitting)
    }
    .textFieldStyle(.roundedBorder)
    .padding()
    .navigationTitle("Sign in")
  }

  private func submit() {
    isSubmitting = true
    Task {
      try? await Task.sleep(for: .seconds(1))
      isSubmitting = false
      onSignedIn()
    }
  }
}
