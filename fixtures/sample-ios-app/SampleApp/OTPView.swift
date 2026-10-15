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
  @FocusState private var isCodeFocused: Bool

  var body: some View {
    VStack(spacing: 16) {
      TextField("Code", text: $code)
        .keyboardType(.numberPad)
        .textFieldStyle(.roundedBorder)
        .focused($isCodeFocused)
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
    .toolbar {
      // The number pad has no return key: "Done" above it is the only way to hide it.
      ToolbarItemGroup(placement: .keyboard) {
        Spacer()
        Button("Done") {
          isCodeFocused = false
        }
      }
    }
  }
}
