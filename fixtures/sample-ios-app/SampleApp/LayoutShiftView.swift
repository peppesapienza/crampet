//
//  LayoutShiftView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// The layout-shift wrong-target test: every 0.5 s a "Decline" button is inserted above
/// "Pay now" or removed again, so "Decline" keeps landing where "Pay now" just was. Every tap is
/// counted, so a test can tell which button it really hit.
struct LayoutShiftView: View {
  @State private var declineShown = false
  @State private var payTaps = 0
  @State private var declineTaps = 0

  var body: some View {
    VStack(spacing: 16) {
      Text("Pay now: \(payTaps), Decline: \(declineTaps)")
        .accessibilityIdentifier("shift.taps")
      if declineShown {
        Button {
          declineTaps += 1
        } label: {
          Text("Decline").frame(maxWidth: .infinity)
        }
        .buttonStyle(.bordered)
        .controlSize(.large)
        .accessibilityIdentifier("shift.decline")
      }
      Button {
        payTaps += 1
      } label: {
        Text("Pay now").frame(maxWidth: .infinity)
      }
      .buttonStyle(.borderedProminent)
      .controlSize(.large)
      .accessibilityIdentifier("shift.pay")
      Spacer()
    }
    .padding()
    .navigationTitle("Layout shift")
    .task {
      while !Task.isCancelled {
        try? await Task.sleep(for: .milliseconds(500))
        declineShown.toggle()
      }
    }
  }
}
