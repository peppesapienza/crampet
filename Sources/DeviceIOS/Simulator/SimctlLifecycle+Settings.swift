import CrampetDevice
import CrampetPrimitives
import CrampetProcesses
import Foundation

// Appearance, status bar, system prompts, permissions and locale: `simctl ui`, `simctl
// status_bar`, `simctl privacy`, and the device's defaults through `simctl spawn`.
extension SimctlLifecycle {
  public func prepare(_ id: DeviceID, settings: DeviceSettings) async throws {
    if let appearance = settings.appearance {
      try await simctl(["ui", id.rawValue, "appearance", appearance.rawValue])
    }
    if let statusBar = settings.statusBar {
      try await simctl(["status_bar", id.rawValue, "override"] + statusBar.simctlArguments)
    }
    if let prevents = settings.preventsSystemPrompts {
      // Password AutoFill off: no "Save Password?" sheet after a sign-in. It takes effect at
      // once, both ways (measured on iOS 27, 2026-10-12); Appium's `autoFillPasswords` does the
      // same.
      try await defaults(
        ["write", "com.apple.WebUI", "AutoFillPasswords", "-bool", prevents ? "NO" : "YES"],
        on: id)
    }
  }

  /// Makes the booted device run in `locale`. A no-op when it already does; otherwise sets the
  /// language and region and reboots, as iOS reads them at boot only (~8 s on an iPhone 17,
  /// measured 2026-10-12). They go in the device's global defaults, not the app's launch
  /// arguments, so the OS's own prompts follow them too.
  func pin(_ locale: DeviceLocale, on id: DeviceID) async throws {
    guard try await self.locale(of: id) != locale else { return }
    try await defaults(["write", "-g", "AppleLanguages", "-array", locale.languageTag], on: id)
    try await defaults(["write", "-g", "AppleLocale", "-string", locale.rawValue], on: id)
    try await reboot(id)
  }

  /// Shuts the device down and boots it again once it has really shut down: `simctl shutdown`
  /// can return while it's still shutting down, and a `boot` then fails (exit status 405, seen
  /// once in five reboots on 2026-10-12).
  private func reboot(_ id: DeviceID) async throws {
    try await shutdown(id)
    let clock = ContinuousClock()
    let deadline = clock.now + .seconds(30)
    while try await list().first(where: { $0.id == id })?.state != .shutdown {
      guard clock.now < deadline else {
        throw CrampetError(
          code: .deviceUnavailable, message: "\(id) didn't shut down within 30 seconds")
      }
      try await Task.sleep(for: .milliseconds(250))
    }
    try await simctl(["boot", id.rawValue])
    try await simctl(["bootstatus", id.rawValue, "-b"], timeout: bootTimeout)
  }

  /// The locale the booted device runs in; `nil` when it has none set or its first language
  /// isn't its region's (`en-AU` with `en_US`).
  func locale(of id: DeviceID) async throws -> DeviceLocale? {
    let region = try await defaults(["read", "-g", "AppleLocale"], on: id, check: false)
    let languages = try await defaults(["read", "-g", "AppleLanguages"], on: id, check: false)
    guard region.succeeded, languages.succeeded,
      let locale = DeviceLocale(
        rawValue: region.stdoutText.trimmingCharacters(in: .whitespacesAndNewlines)),
      languages.stdoutText.firstPropertyListItem == locale.languageTag
    else { return nil }
    return locale
  }

  /// `defaults` inside the device.
  @discardableResult
  private func defaults(_ arguments: [String], on id: DeviceID, check: Bool = true) async throws
    -> ProcessOutput
  {
    try await simctl(["spawn", id.rawValue, "defaults"] + arguments, check: check)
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

extension String {
  /// The first item of an old-style (OpenStep) property-list array, as `defaults read` prints it:
  /// `en-AU` from `(\n    "en-AU"\n)`.
  fileprivate var firstPropertyListItem: String? {
    guard let open = firstIndex(of: "(") else { return nil }
    let item = self[index(after: open)...].prefix { $0 != "," && $0 != ")" }
      .trimmingCharacters(in: .whitespacesAndNewlines)
    let unquoted = item.trimmingCharacters(in: CharacterSet(charactersIn: "\""))
    return unquoted.isEmpty ? nil : unquoted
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
