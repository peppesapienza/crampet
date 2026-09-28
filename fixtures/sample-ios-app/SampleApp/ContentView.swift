//
//  ContentView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

struct ContentView: View {
  var body: some View {
    TabView {
      Tab("Home", systemImage: "house") {
        Text("Home")
          .accessibilityIdentifier("tab.home")
      }
      Tab("Pay", systemImage: "creditcard") {
        Text("Pay")
          .accessibilityIdentifier("tab.pay")
      }
      Tab("Settings", systemImage: "gear") {
        Text("Settings")
          .accessibilityIdentifier("tab.settings")
      }
    }
  }
}

#Preview {
  ContentView()
}
