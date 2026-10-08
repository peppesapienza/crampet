//
//  SettingsView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import CoreLocation
import SwiftUI
import UserNotifications

struct SettingsView: View {
  @Environment(AppState.self) private var appState
  @State private var notificationsOn = false
  @State private var location = LocationPermission()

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
        // A system permission alert that still shows on the iOS 27 simulator (the notifications
        // one stays pending there).
        Button("Use my location") {
          location.request()
        }
        .accessibilityIdentifier("settings.location")
        Text(location.statusText)
          .accessibilityIdentifier("settings.locationStatus")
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

/// The app's location permission, for the system-alert tests: `request()` shows the prompt while
/// the status is not determined.
@Observable
final class LocationPermission: NSObject, CLLocationManagerDelegate {
  private let manager = CLLocationManager()
  private(set) var status: CLAuthorizationStatus

  override init() {
    status = manager.authorizationStatus
    super.init()
    manager.delegate = self
  }

  func request() {
    manager.requestWhenInUseAuthorization()
  }

  /// "Location: not asked", "Location: allowed" or "Location: denied".
  var statusText: String {
    switch status {
    case .notDetermined: "Location: not asked"
    case .authorizedWhenInUse, .authorizedAlways: "Location: allowed"
    default: "Location: denied"
    }
  }

  nonisolated func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
    let status = manager.authorizationStatus
    Task { @MainActor in self.status = status }
  }
}
