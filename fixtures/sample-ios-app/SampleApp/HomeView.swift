//
//  HomeView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

struct HomeView: View {
  @State private var showDetails = false

  var body: some View {
    NavigationStack {
      VStack(spacing: 24) {
        Text("Welcome back")
          .font(.title)
          .accessibilityIdentifier("home.greeting")
        // Deliberately no accessibilityIdentifier.
        Button("Show details") {
          showDetails = true
        }
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .accessibilityElement(children: .contain)
      .accessibilityIdentifier("tab.home")
      .navigationTitle("Home")
      .sheet(isPresented: $showDetails) {
        DetailsView()
      }
    }
  }
}
