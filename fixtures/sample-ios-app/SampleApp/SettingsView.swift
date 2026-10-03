//
//  SettingsView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI
import UserNotifications

struct SettingsView: View {
  @Environment(AppState.self) private var appState
  @State private var notificationsOn = false

  var body: some View {
    NavigationStack {
      List {
        Toggle("Notifications", isOn: $notificationsOn)
          .accessibilityIdentifier("settings.notifications")
          .onChange(of: notificationsOn) { _, isOn in
            if isOn {
              Task { await requestNotifications() }
            }
          }
        // Deliberately no accessibilityIdentifier on the two rows below.
        NavigationLink("About (UIKit)") {
          AboutUIKitView()
            .navigationTitle("About")
        }
        NavigationLink("Help (Web)") {
          HelpWebView()
            .navigationTitle("Help")
        }
        NavigationLink("Layout shift") {
          LayoutShiftView()
        }
        .accessibilityIdentifier("settings.layoutShift")
        Button("Sign out", role: .destructive) {
          appState.signOut()
        }
        .accessibilityIdentifier("settings.signOut")
      }
      .accessibilityIdentifier("tab.settings")
      .navigationTitle("Settings")
    }
  }

  /// Shows the system permission prompt the first time (while the status is not determined).
  private func requestNotifications() async {
    let center = UNUserNotificationCenter.current()
    let granted = try? await center.requestAuthorization(options: [.alert, .badge, .sound])
    notificationsOn = granted ?? false
  }
}
