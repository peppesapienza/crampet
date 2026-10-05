import Foundation

public struct HealthInfo: Codable, Sendable, Hashable {
  public let protocolVersion: Int
  public let driverVersion: String
  public let platform: Platform
  public let osVersion: String
  public let deviceName: String
  public let uptimeMs: Int
  /// Paths of the commands this driver handles, sorted. Anything else answers 404
  /// `UNKNOWN_COMMAND`.
  public let supportedCommands: [String]

  public init(
    protocolVersion: Int = DriverCommands.version,
    driverVersion: String,
    platform: Platform,
    osVersion: String,
    deviceName: String,
    uptimeMs: Int,
    supportedCommands: [String]
  ) {
    self.protocolVersion = protocolVersion
    self.driverVersion = driverVersion
    self.platform = platform
    self.osVersion = osVersion
    self.deviceName = deviceName
    self.uptimeMs = uptimeMs
    self.supportedCommands = supportedCommands
  }
}

extension HealthInfo {
  public enum Platform: String, Codable, Sendable {
    case ios
    case android
  }
}

public struct AppPayload: Codable, Sendable, Hashable {
  public let appId: String

  public init(appId: String) {
    self.appId = appId
  }
}

public struct AppStatus: Codable, Sendable, Hashable {
  public enum State: String, Codable, Sendable {
    case unknown
    case notRunning
    case background
    case foreground
  }

  public let appId: String
  public let state: State

  public init(appId: String, state: State) {
    self.appId = appId
    self.state = state
  }
}

public struct SnapshotPayload: Codable, Sendable, Hashable {
  public let appId: String
  public let maxDepth: Int?
  public let includeSystemSurfaces: Bool

  public init(appId: String, maxDepth: Int? = nil, includeSystemSurfaces: Bool = true) {
    self.appId = appId
    self.maxDepth = maxDepth
    self.includeSystemSurfaces = includeSystemSurfaces
  }
}

extension AlertPayload {
  public enum Action: Codable, Sendable, Hashable {
    case get
    case accept
    case dismiss
    case tapButton(label: String)
  }
}

public struct AlertPayload: Codable, Sendable, Hashable {
  public let action: Action
  /// Also look for alert-style prompts inside this app (alerts, and sheets such as the system's
  /// "Save Password?"); without it, only system (SpringBoard) alerts count.
  public let appId: String?
  public let timeoutMs: Int

  public init(action: Action, appId: String? = nil, timeoutMs: Int = 2000) {
    self.action = action
    self.appId = appId
    self.timeoutMs = timeoutMs
  }
}

extension AlertResult {
  public struct Alert: Codable, Sendable, Hashable {
    public let title: String?
    public let message: String?
    public let buttons: [String]

    public init(title: String?, message: String?, buttons: [String]) {
      self.title = title
      self.message = message
      self.buttons = buttons
    }
  }
}

public struct AlertResult: Codable, Sendable, Hashable {
  /// The alert as it was before acting on it.
  public let alert: Alert?

  public init(alert: Alert?) {
    self.alert = alert
  }
}

extension ButtonPayload {
  public enum Button: String, Codable, Sendable {
    case home
    case back
    case volumeUp
    case volumeDown
  }
}

public struct ButtonPayload: Codable, Sendable, Hashable {
  public let button: Button

  public init(button: Button) {
    self.button = button
  }
}

public struct ScreenshotResult: Codable, Sendable, Hashable {
  public let png: Data

  public init(png: Data) {
    self.png = png
  }
}
