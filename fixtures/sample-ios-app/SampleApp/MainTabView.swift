//
//  MainTabView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// Signed-in root. Each tab's root view carries `tab.home`, `tab.pay` or `tab.settings`.
struct MainTabView: View {
  var body: some View {
    TabView {
      Tab("Home", systemImage: "house") {
        HomeView()
      }
      Tab("Pay", systemImage: "creditcard") {
        PayView()
      }
      Tab("Settings", systemImage: "gear") {
        SettingsView()
      }
    }
  }
}
