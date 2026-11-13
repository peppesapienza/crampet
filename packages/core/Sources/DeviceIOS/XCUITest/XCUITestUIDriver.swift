import CrampetDevice
import CrampetDriver
import CrampetPrimitives
import Foundation

/// The `UIDriver` port on CrampetDriver: translates the Device context's queries and actions into
/// the driver's wire types and sends them through `DriverClient`, which turns driver errors into
/// `CrampetError`s with the same code (`TARGET_NOT_FOUND`, `ALERT_NOT_FOUND`, …).
public struct XCUITestUIDriver: UIDriver {
  public let client: DriverClient

  /// Room above a command's own timeout for the driver's waits (XCTest's idle wait, scrolling,
  /// the coordinate fallback, a prompt settling) before the HTTP request gives up.
  private static let transportMargin = Duration.seconds(30)

  /// A capture takes ~100 ms; one that takes this long is lost, and the next request replaces it.
  private static let frameTimeout = Duration.seconds(5)

  public init(client: DriverClient) {
    self.client = client
  }

  public func health() async throws -> UIDriverHealth {
    let health = try await client.send(.health)
    guard health.protocolVersion == DriverCommands.version else {
      throw CrampetError(
        code: .driverProtocolMismatch,
        message: """
          The driver speaks protocol v\(health.protocolVersion); this host needs \
          v\(DriverCommands.version)
          """,
        hint: "Rebuild the driver")
    }
    return UIDriverHealth(health)
  }

  public func appState(of appID: String) async throws -> AppState {
    AppState(try await client.send(.appState, AppPayload(appId: appID)).state)
  }

  public func activate(_ appID: String) async throws -> AppState {
    AppState(try await client.send(.activate, AppPayload(appId: appID)).state)
  }

  public func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool)
    async throws -> Snapshot
  {
    try await client.snapshot(
      of: appID, generation: generation, includingSystemSurfaces: includingSystemSurfaces)
  }

  public func act(
    _ action: ElementAction, on target: ElementTarget, in appID: String,
    timeout: Duration
  ) async throws -> ActionOutcome {
    let payload = ActPayload(
      appId: appID, target: try ActPayload.Target(target), action: ActPayload.Action(action),
      timeoutMs: timeout.milliseconds)
    let result = try await client.send(.act, payload, timeout: timeout + Self.transportMargin)
    return ActionOutcome(result)
  }

  public func swipe(from start: Point, to end: Point, duration: Duration) async throws {
    _ = try await client.send(
      .swipe, SwipePayload(from: start, to: end, durationMs: duration.milliseconds),
      timeout: duration + Self.transportMargin)
  }

  public func alert(in appID: String, timeout: Duration) async throws -> DeviceAlert? {
    try await sendAlert(.get, in: appID, timeout: timeout)
  }

  public func handleAlert(_ action: DeviceAlert.Action, in appID: String, timeout: Duration)
    async throws -> DeviceAlert
  {
    // The driver answers ALERT_NOT_FOUND rather than act on no alert.
    guard let alert = try await sendAlert(AlertPayload.Action(action), in: appID, timeout: timeout)
    else {
      throw CrampetError(
        code: .driverProtocolMismatch, message: "The driver answered an alert, but returned none")
    }
    return alert
  }

  public func pressButton(_ button: DeviceButton) async throws {
    _ = try await client.send(.pressButton, ButtonPayload(button: ButtonPayload.Button(button)))
  }

  public func hideKeyboard(in appID: String) async throws {
    _ = try await client.send(.hideKeyboard, AppPayload(appId: appID))
  }

  public func screenFrame(scale: Double) async throws -> DeviceFrame {
    DeviceFrame(
      try await client.send(.screenFrame, FramePayload(scale: scale), timeout: Self.frameTimeout))
  }

  private func sendAlert(_ action: AlertPayload.Action, in appID: String, timeout: Duration)
    async throws -> DeviceAlert?
  {
    let payload = AlertPayload(action: action, appId: appID, timeoutMs: timeout.milliseconds)
    let result = try await client.send(.alert, payload, timeout: timeout + Self.transportMargin)
    return result.alert.map(DeviceAlert.init)
  }
}

extension ActPayload.Target {
  fileprivate init(_ target: ElementTarget) throws {
    switch target {
    case .element(let query, let expectedFrame):
      self = .element(query: try CrampetDriver.ElementQuery(query), expectedFrame: expectedFrame)
    case .point(let point):
      self = .point(x: point.x, y: point.y)
    }
  }
}

extension CrampetDriver.ElementQuery {
  /// The wire query for a Device query: the same keys, with `nativeType` as the element type.
  fileprivate init(_ query: CrampetDevice.ElementQuery) throws {
    guard
      let wire = CrampetDriver.ElementQuery(
        elementType: query.nativeType.map(ElementType.init(rawValue:)),
        identifier: query.identifier, label: query.label, text: query.text, index: query.index)
    else {
      throw CrampetError(code: .invalidArguments, message: "\(query) has no identity key")
    }
    self = wire
  }
}

extension ActPayload.Action {
  fileprivate init(_ action: ElementAction) {
    self =
      switch action {
      case .tap: .tap
      case .doubleTap: .doubleTap
      case .longPress(let duration): .longPress(durationMs: duration.milliseconds)
      case .typeText(let text, let replace): .typeText(text: text, replace: replace)
      case .clear: .clear
      case .scrollIntoView: .scrollIntoView
      }
  }
}

extension ActionOutcome {
  fileprivate init(_ result: ActResult) {
    let method: Method =
      switch result.method {
      case .element: .element
      case .coordinateAtResolvedFrame: .coordinateAtResolvedFrame
      case .point: .point
      }
    self.init(method: method, resolvedFrame: result.resolvedFrame, matches: result.matches)
  }
}

extension UIDriverHealth {
  fileprivate init(_ health: HealthInfo) {
    self.init(
      driverVersion: health.driverVersion, osVersion: health.osVersion,
      deviceName: health.deviceName, uptime: .milliseconds(health.uptimeMs))
  }
}

extension AppState {
  fileprivate init(_ state: AppStatus.State) {
    self =
      switch state {
      case .notRunning: .notRunning
      case .background: .background
      case .foreground: .foreground
      case .unknown: .unknown
      }
  }
}

extension DeviceAlert {
  fileprivate init(_ alert: AlertResult.Alert) {
    self.init(title: alert.title, message: alert.message, buttons: alert.buttons)
  }
}

extension DeviceFrame {
  fileprivate init(_ frame: ScreenFrame) {
    self.init(
      jpeg: frame.jpeg, size: Size(width: Double(frame.width), height: Double(frame.height)),
      capturedAt: frame.capturedAt)
  }
}

extension AlertPayload.Action {
  fileprivate init(_ action: DeviceAlert.Action) {
    self =
      switch action {
      case .accept: .accept
      case .dismiss: .dismiss
      case .tapButton(let label): .tapButton(label: label)
      }
  }
}

extension ButtonPayload.Button {
  fileprivate init(_ button: DeviceButton) {
    self =
      switch button {
      case .home: .home
      case .back: .back
      }
  }
}
