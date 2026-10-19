public enum DriverCommands {
  /// Version of the `/v1` command set; `health` reports it as `protocolVersion`.
  public static let version = 1

  public static let all: [any DriverEndpoint.Type] = [
    HealthCommand.self,
    ActivateCommand.self,
    AppStateCommand.self,
    SnapshotCommand.self,
    ActCommand.self,
    SwipeCommand.self,
    AlertCommand.self,
    PressButtonCommand.self,
    ScreenshotCommand.self,
    ScreenFrameCommand.self,
    HideKeyboardCommand.self,
    ShutdownCommand.self,
  ]
}

// MARK: - Commands

public struct HealthCommand: DriverCommand<EmptyPayload, HealthInfo> {
  public static let method = HTTPMethod.get
  public static let path = "/v1/health"
  public init() {}
}

extension DriverCommand where Self == HealthCommand {
  public static var health: Self { Self() }
}

public struct ActivateCommand: DriverCommand<AppPayload, AppStatus> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/app/activate"
  public init() {}
}

extension DriverCommand where Self == ActivateCommand {
  public static var activate: Self { Self() }
}

public struct AppStateCommand: DriverCommand<AppPayload, AppStatus> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/app/state"
  public init() {}
}

extension DriverCommand where Self == AppStateCommand {
  public static var appState: Self { Self() }
}

public struct SnapshotCommand: DriverCommand<SnapshotPayload, RawSnapshot> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/snapshot"
  public init() {}
}

extension DriverCommand where Self == SnapshotCommand {
  public static var snapshot: Self { Self() }
}

public struct ActCommand: DriverCommand<ActPayload, ActResult> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/act"
  public init() {}
}

extension DriverCommand where Self == ActCommand {
  public static var act: Self { Self() }
}

public struct SwipeCommand: DriverCommand<SwipePayload, EmptyPayload> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/swipe"
  public init() {}
}

extension DriverCommand where Self == SwipeCommand {
  public static var swipe: Self { Self() }
}

public struct AlertCommand: DriverCommand<AlertPayload, AlertResult> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/alert"
  public init() {}
}

extension DriverCommand where Self == AlertCommand {
  public static var alert: Self { Self() }
}

public struct PressButtonCommand: DriverCommand<ButtonPayload, EmptyPayload> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/button"
  public init() {}
}

extension DriverCommand where Self == PressButtonCommand {
  public static var pressButton: Self { Self() }
}

public struct ScreenshotCommand: DriverCommand<EmptyPayload, ScreenshotResult> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/screenshot"
  public init() {}
}

extension DriverCommand where Self == ScreenshotCommand {
  public static var screenshot: Self { Self() }
}

/// One frame for the app's live mirror (D62), answered as the JPEG itself.
public struct ScreenFrameCommand: DriverRawCommand<FramePayload, ScreenFrame> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/screen/frame"
  public init() {}
}

extension DriverRawCommand where Self == ScreenFrameCommand {
  public static var screenFrame: Self { Self() }
}

public struct HideKeyboardCommand: DriverCommand<AppPayload, EmptyPayload> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/keyboard/hide"
  public init() {}
}

extension DriverCommand where Self == HideKeyboardCommand {
  public static var hideKeyboard: Self { Self() }
}

public struct ShutdownCommand: DriverCommand<EmptyPayload, EmptyPayload> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/shutdown"
  public init() {}
}

extension DriverCommand where Self == ShutdownCommand {
  public static var shutdown: Self { Self() }
}
