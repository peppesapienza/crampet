//
//  ToastView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// A bottom toast that swallows every touch on its frame, so a tap aimed at whatever it
/// covers (the "Done" button on the single-use card screen) never reaches that control.
struct ToastView: View {
  let message: String

  var body: some View {
    Text(message)
      .font(.headline)
      .foregroundStyle(.white)
      .frame(maxWidth: .infinity, minHeight: 88)
      .background(.black.opacity(0.85), in: .rect(cornerRadius: 16))
      .padding(.horizontal, 8)
      .contentShape(.rect)
      .onTapGesture {}  // Consume taps instead of passing them to the view underneath.
      .accessibilityElement(children: .combine)
      .accessibilityIdentifier("toast.message")
  }
}
