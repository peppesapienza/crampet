//
//  DetailsView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// Sheet presented from Home.
struct DetailsView: View {
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    VStack(spacing: 24) {
      Text("Details")
        .font(.title.bold())
      Text("Your account is in good standing. There is nothing else to see here.")
        .multilineTextAlignment(.center)
      Button("Close") {
        dismiss()
      }
      .buttonStyle(.bordered)
      .accessibilityIdentifier("details.close")
    }
    .padding()
  }
}
