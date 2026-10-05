/// How a device should look before a run, so screenshots and recordings are stable and the app
/// sees the same environment every time. `nil` leaves a setting as it is.
///
/// Locale isn't here: on iOS changing it needs a reboot; it belongs to the device spec instead.
public struct DeviceSettings: Codable, Sendable, Hashable {
  public enum Appearance: String, Codable, Sendable, Hashable {
    case light
    case dark
  }

  public let appearance: Appearance?
  public let statusBar: StatusBar?

  public init(appearance: Appearance? = nil, statusBar: StatusBar? = nil) {
    self.appearance = appearance
    self.statusBar = statusBar
  }

  /// Light appearance and a clean status bar.
  public static let standard = DeviceSettings(appearance: .light, statusBar: .clean)
}

extension DeviceSettings {
  /// Fixed status-bar values (iOS `simctl status_bar`, Android demo mode).
  public struct StatusBar: Codable, Sendable, Hashable {
    public enum BatteryState: String, Codable, Sendable, Hashable {
      case charging
      case charged
      case discharging
    }

    /// Shown as is, e.g. `9:41`.
    public let time: String
    /// 0–100.
    public let batteryLevel: Int
    public let batteryState: BatteryState
    /// 0–3.
    public let wifiBars: Int
    /// 0–4.
    public let cellularBars: Int

    public init(
      time: String, batteryLevel: Int, batteryState: BatteryState, wifiBars: Int, cellularBars: Int
    ) {
      self.time = time
      self.batteryLevel = batteryLevel
      self.batteryState = batteryState
      self.wifiBars = wifiBars
      self.cellularBars = cellularBars
    }

    /// 9:41, full battery, full Wi-Fi and cellular bars.
    public static let clean = StatusBar(
      time: "9:41", batteryLevel: 100, batteryState: .charged, wifiBars: 3, cellularBars: 4)
  }
}
