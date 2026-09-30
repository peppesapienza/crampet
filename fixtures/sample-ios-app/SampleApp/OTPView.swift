//
//  OTPView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// One-time code step, skipped with `-crampetTestMode`. The only valid code is 123456.
struct OTPView: View {
  let onVerified: () -> Void

  @State private var code = ""
  @State private var showError = false

  var body: some View {
    VStack(spacing: 16) {
      TextField("Code", text: $code)
        .keyboardType(.numberPad)
        .textFieldStyle(.roundedBorder)
        .accessibilityIdentifier("otp.code")
      if showError {
        Text("Invalid code")
          .foregroundStyle(.red)
          .accessibilityIdentifier("otp.error")
      }
      Button("Verify") {
        if code == "123456" {
          onVerified()
        } else {
          showError = true
        }
      }
      .buttonStyle(.borderedProminent)
      .accessibilityIdentifier("otp.verify")
    }
    .padding()
    .navigationTitle("Verification")
  }
}
