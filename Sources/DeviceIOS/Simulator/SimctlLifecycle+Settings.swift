import CrampetDevice
import CrampetPrimitives

// Appearance, status bar and permissions: `simctl ui`, `simctl status_bar`, `simctl privacy`.
extension SimctlLifecycle {
  public func prepare(_ id: DeviceID, settings: DeviceSettings) async throws {
    if let appearance = settings.appearance {
      try await simctl(["ui", id.rawValue, "appearance", appearance.rawValue])
    }
    if let statusBar = settings.statusBar {
      try await simctl(["status_bar", id.rawValue, "override"] + statusBar.simctlArguments)
    }
  }

  /// `simctl privacy` can't set camera or notifications: those prompts are handled in the flow.
  public func setPermission(
    _ permission: Permission, _ state: Permission.State, appID: String, on id: DeviceID
  ) async throws {
    guard let service = permission.simctlService else {
      throw CrampetError(
        code: .unsupported,
        message: "iOS simulators can't set the \(permission.rawValue) permission",
        hint: "Let the app ask, and accept or dismiss the system prompt in the flow")
    }
    try await simctl(["privacy", id.rawValue, state.simctlAction, service, appID])
  }
}

extension DeviceSettings.StatusBar {
  /// `simctl status_bar override` flags.
  fileprivate var simctlArguments: [String] {
    [
      "--time", time,
      "--batteryLevel", String(batteryLevel),
      "--batteryState", batteryState.rawValue,
      "--wifiMode", "active", "--wifiBars", String(wifiBars),
      "--cellularMode", "active", "--cellularBars", String(cellularBars),
      "--dataNetwork", "wifi",
    ]
  }
}

extension Permission {
  /// The `simctl privacy` service; `nil` when simctl has none.
  var simctlService: String? {
    switch self {
    case .calendar: "calendar"
    case .contacts: "contacts"
    case .location: "location"
    case .locationAlways: "location-always"
    case .mediaLibrary: "media-library"
    case .microphone: "microphone"
    case .motion: "motion"
    case .photos: "photos"
    case .photosAddOnly: "photos-add"
    case .reminders: "reminders"
    case .siri: "siri"
    case .camera, .notifications: nil
    }
  }
}

extension Permission.State {
  fileprivate var simctlAction: String {
    switch self {
    case .granted: "grant"
    case .denied: "revoke"
    case .notDetermined: "reset"
    }
  }
}
