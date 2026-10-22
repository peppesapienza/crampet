import CrampetDevice
import CrampetDriver
import CrampetHTTP
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetDeviceIOS

/// `XCUITestUIDriver` maps the `UIDriver` port onto the driver's wire types, checked against the
/// real driver-side `HTTPServer` + `DriverRouter` with handlers that record what arrives.
@MainActor
struct XCUITestUIDriverTests {
  static let token = "secret"
  static let appID = "dev.crampet.fixtures.sampleapp"
  static let query = CrampetDevice.ElementQuery(nativeType: "button", identifier: "suc.done")!
  static let frame = Rect(x: 24, y: 612, width: 342, height: 50)

  // MARK: act

  nonisolated static let actions: [(ElementAction, ActPayload.Action)] = [
    (.tap, .tap),
    (.doubleTap, .doubleTap),
    (.longPress(.milliseconds(1500)), .longPress(durationMs: 1500)),
    (.typeText("hello", replace: true), .typeText(text: "hello", replace: true)),
    (.typeText("more", replace: false), .typeText(text: "more", replace: false)),
    (.clear, .clear),
    (.scrollIntoView, .scrollIntoView),
  ]

  @Test(arguments: actions)
  func everyActionReachesTheDriver(_ action: ElementAction, wire: ActPayload.Action) async throws {
    let received = try await payloads(
      of: .act,
      answering: ActResult(method: .element, resolvedFrame: Self.frame, matches: 1, durationMs: 5)
    ) { driver in
      let outcome = try await driver.act(
        action, on: .element(Self.query, expectedFrame: Self.frame), in: Self.appID,
        timeout: .milliseconds(2500))
      #expect(outcome == ActionOutcome(method: .element, resolvedFrame: Self.frame, matches: 1))
    }
    let payload = try #require(received.first)
    #expect(payload.appId == Self.appID)
    #expect(payload.action == wire)
    #expect(payload.timeoutMs == 2500)
    #expect(
      payload.target
        == .element(
          query: CrampetDriver.ElementQuery.identifier("suc.done").type(.button),
          expectedFrame: Self.frame))
  }

  @Test func queriesKeepEveryKey() async throws {
    let received = try await payloads(
      of: .act,
      answering: ActResult(method: .element, resolvedFrame: nil, matches: 3, durationMs: 5)
    ) { driver in
      let query = CrampetDevice.ElementQuery(
        nativeType: "cell", identifier: "row", label: "Single-use card", text: "Card", index: 2)!
      _ = try await driver.act(
        .tap, on: .element(query, expectedFrame: nil), in: Self.appID, timeout: .seconds(1))
    }
    let wire = CrampetDriver.ElementQuery.identifier("row").label("Single-use card").text("Card")
      .type("cell").index(2)
    #expect(received.map(\.target) == [.element(query: wire, expectedFrame: nil)])
  }

  @Test func pointTargetsAreSentAsPoints() async throws {
    let received = try await payloads(
      of: .act, answering: ActResult(method: .point, resolvedFrame: nil, matches: 0, durationMs: 5)
    ) { driver in
      let outcome = try await driver.act(
        .longPress(.seconds(1)), on: .point(Point(x: 120, y: 340.5)), in: Self.appID,
        timeout: .seconds(1))
      #expect(outcome == ActionOutcome(method: .point, resolvedFrame: nil, matches: 0))
    }
    #expect(received.map(\.target) == [.point(x: 120, y: 340.5)])
    #expect(received.map(\.action) == [.longPress(durationMs: 1000)])
  }

  @Test func theFallbackIsReported() async throws {
    try await payloads(
      of: .act,
      answering: ActResult(
        method: .coordinateAtResolvedFrame, resolvedFrame: Self.frame, matches: 2, durationMs: 5)
    ) { driver in
      let outcome = try await driver.act(
        .tap, on: .element(Self.query.index(1), expectedFrame: nil), in: Self.appID,
        timeout: .seconds(1))
      #expect(
        outcome
          == ActionOutcome(
            method: .coordinateAtResolvedFrame, resolvedFrame: Self.frame, matches: 2))
    }
  }

  nonisolated static let refusals: [DriverError.Code] = [
    .targetNotFound, .targetAmbiguous, .targetMoved, .targetNotHittable, .notFocused,
    .appNotRunning, .xctestException, .invalidArguments, .unsupported,
  ]

  @Test(arguments: refusals)
  func refusalsKeepTheirCode(_ code: DriverError.Code) async throws {
    try await withDriver { router in
      router.handle(.act) { _ throws(DriverError) in
        throw DriverError(code: code, message: "Refused", hint: "Observe again")
      }
    } run: { driver in
      let error = await #expect(throws: CrampetError.self) {
        try await driver.act(
          .tap, on: .element(Self.query, expectedFrame: nil), in: Self.appID, timeout: .seconds(1))
      }
      #expect(error?.code.rawValue == code.rawValue)
      #expect(error?.message == "Refused")
      #expect(error?.hint == "Observe again")
    }
  }

  // MARK: Health and app state

  @Test func healthIsMapped() async throws {
    try await withDriver { router in
      router.handle(.health) { _ in Self.health(protocolVersion: DriverCommands.version) }
    } run: { driver in
      let health = try await driver.health()
      #expect(
        health
          == UIDriverHealth(
            driverVersion: "0.1.0", osVersion: "27.0", deviceName: "iPhone 17",
            uptime: .milliseconds(4200)))
    }
  }

  @Test func anotherProtocolIsAMismatch() async throws {
    try await withDriver { router in
      router.handle(.health) { _ in Self.health(protocolVersion: DriverCommands.version + 1) }
    } run: { driver in
      let error = await #expect(throws: CrampetError.self) { try await driver.health() }
      #expect(error?.code == .driverProtocolMismatch)
    }
  }

  nonisolated static let states: [(AppStatus.State, AppState)] = [
    (.notRunning, .notRunning), (.background, .background), (.foreground, .foreground),
    (.unknown, .unknown),
  ]

  @Test(arguments: states)
  func appStatesAreMapped(_ wire: AppStatus.State, state: AppState) async throws {
    var asked: [String] = []
    try await withDriver { router in
      router.handle(.appState) { payload in
        asked.append("state \(payload.appId)")
        return AppStatus(appId: payload.appId, state: wire)
      }
      router.handle(.activate) { payload in
        asked.append("activate \(payload.appId)")
        return AppStatus(appId: payload.appId, state: wire)
      }
    } run: { driver in
      let current = try await driver.appState(of: Self.appID)
      let activated = try await driver.activate(Self.appID)
      #expect([current, activated] == [state, state])
    }
    #expect(asked == ["state \(Self.appID)", "activate \(Self.appID)"])
  }

  // MARK: Gestures and buttons

  @Test func swipesAreRawPoints() async throws {
    let received = try await payloads(of: .swipe, answering: EmptyPayload()) { driver in
      try await driver.swipe(
        from: Point(x: 200, y: 300), to: Point(x: 200, y: 750), duration: .milliseconds(250))
    }
    #expect(
      received
        == [SwipePayload(from: Point(x: 200, y: 300), to: Point(x: 200, y: 750), durationMs: 250)])
  }

  @Test(arguments: [(DeviceButton.home, ButtonPayload.Button.home), (.back, .back)])
  func buttonsAreMapped(_ button: DeviceButton, wire: ButtonPayload.Button) async throws {
    let received = try await payloads(of: .pressButton, answering: EmptyPayload()) { driver in
      try await driver.pressButton(button)
    }
    #expect(received.map(\.button) == [wire])
  }

  @Test func aButtonThePlatformLacksIsUnsupported() async throws {
    try await withDriver { router in
      router.handle(.pressButton) { _ throws(DriverError) in
        throw DriverError(code: .unsupported, message: "iOS has no back button")
      }
    } run: { driver in
      let error = await #expect(throws: CrampetError.self) { try await driver.pressButton(.back) }
      #expect(error == CrampetError(code: .unsupported, message: "iOS has no back button"))
    }
  }

  @Test func hideKeyboardNamesTheApp() async throws {
    let received = try await payloads(of: .hideKeyboard, answering: EmptyPayload()) { driver in
      try await driver.hideKeyboard(in: Self.appID)
    }
    #expect(received == [AppPayload(appId: Self.appID)])
  }

  // MARK: Alerts

  static let wireAlert = AlertResult.Alert(
    title: "“SampleApp” Would Like to Send You Notifications", message: "Alerts, sounds…",
    buttons: ["Don’t Allow", "Allow"])
  static let alert = DeviceAlert(
    title: "“SampleApp” Would Like to Send You Notifications", message: "Alerts, sounds…",
    buttons: ["Don’t Allow", "Allow"])

  @Test func readingAnAlert() async throws {
    var received: [AlertPayload] = []
    try await withDriver { router in
      router.handle(.alert) { payload in
        received.append(payload)
        return AlertResult(alert: received.count == 1 ? Self.wireAlert : nil)
      }
    } run: { driver in
      let showing = try await driver.alert(in: Self.appID, timeout: .milliseconds(1500))
      let gone = try await driver.alert(in: Self.appID, timeout: .zero)
      #expect(showing == Self.alert)
      #expect(gone == nil)
    }
    #expect(
      received == [
        AlertPayload(action: .get, appId: Self.appID, timeoutMs: 1500),
        AlertPayload(action: .get, appId: Self.appID, timeoutMs: 0),
      ])
  }

  nonisolated static let alertActions: [(DeviceAlert.Action, AlertPayload.Action)] = [
    (.accept, .accept), (.dismiss, .dismiss), (.tapButton("Allow"), .tapButton(label: "Allow")),
  ]

  @Test(arguments: alertActions)
  func answeringAnAlert(_ action: DeviceAlert.Action, wire: AlertPayload.Action) async throws {
    let received = try await payloads(of: .alert, answering: AlertResult(alert: Self.wireAlert)) {
      driver in
      let answered = try await driver.handleAlert(action, in: Self.appID, timeout: .seconds(2))
      #expect(answered == Self.alert)
    }
    #expect(received == [AlertPayload(action: wire, appId: Self.appID, timeoutMs: 2000)])
  }

  @Test func answeringNoAlertIsAlertNotFound() async throws {
    try await withDriver { router in
      router.handle(.alert) { _ throws(DriverError) in
        throw DriverError(code: .alertNotFound, message: "No alert or prompt is showing")
      }
    } run: { driver in
      let error = await #expect(throws: CrampetError.self) {
        try await driver.handleAlert(.accept, in: Self.appID, timeout: .milliseconds(100))
      }
      #expect(error?.code == .alertNotFound)
    }
  }

  @Test func aMissingAlertButtonIsTargetNotFound() async throws {
    try await withDriver { router in
      router.handle(.alert) { _ throws(DriverError) in
        throw DriverError(
          code: .targetNotFound, message: "The alert has no \"Later\" button",
          hint: "Buttons: Don’t Allow, Allow")
      }
    } run: { driver in
      let error = await #expect(throws: CrampetError.self) {
        try await driver.handleAlert(.tapButton("Later"), in: Self.appID, timeout: .seconds(1))
      }
      #expect(error?.code == .targetNotFound)
      #expect(error?.hint == "Buttons: Don’t Allow, Allow")
    }
  }

  // MARK: screenFrame

  @Test func aFrameIsFetchedAtTheScaleAsked() async throws {
    let capturedAt = Date(timeIntervalSince1970: 1_792_000_000.5)
    let scales = Mutex<[Double]>([])
    try await withDriver { router in
      router.handle(.screenFrame) { payload in
        scales.withLock { $0.append(payload.scale) }
        return ScreenFrame(
          jpeg: Data([0xFF, 0xD8, 0xFF, 0xD9]), width: 196, height: 426, capture: payload.capture,
          capturedAt: capturedAt, captureMs: 104)
      }
    } run: { driver in
      let frame = try await driver.screenFrame(scale: 0.25)
      #expect(
        frame
          == DeviceFrame(
            jpeg: Data([0xFF, 0xD8, 0xFF, 0xD9]), size: Size(width: 196, height: 426),
            capturedAt: capturedAt))
    }
    #expect(scales.withLock(\.self) == [0.25])
  }

  @Test func aFrameThatFailsKeepsItsCode() async throws {
    try await withDriver { router in
      router.handle(.screenFrame) { _ throws(DriverError) in
        throw DriverError(code: .unsupported, message: "No screenshot")
      }
    } run: { driver in
      let error = await #expect(throws: CrampetError.self) {
        try await driver.screenFrame(scale: 0.5)
      }
      #expect(error?.code == .unsupported)
    }
  }

  // MARK: - Helpers

  static func health(protocolVersion: Int) -> HealthInfo {
    HealthInfo(
      protocolVersion: protocolVersion, driverVersion: "0.1.0", platform: .ios, osVersion: "27.0",
      deviceName: "iPhone 17", uptimeMs: 4200, supportedCommands: ["/v1/health"])
  }

  /// Runs `body` against a driver whose routes `configure` sets up.
  func withDriver(
    _ configure: (DriverRouter) -> Void, run body: (XCUITestUIDriver) async throws -> Void
  ) async throws {
    try await withDriverRouter(token: Self.token, configure) { port in
      try await body(XCUITestUIDriver(client: DriverClient(port: port, token: Self.token)))
    }
  }

  /// Runs `body` against a driver that answers `command` with `result`; the payloads it received.
  @discardableResult
  func payloads<C: DriverCommand>(
    of command: C, answering result: C.Result, run body: (XCUITestUIDriver) async throws -> Void
  ) async throws -> [C.Payload] {
    var received: [C.Payload] = []
    try await withDriver { router in
      router.handle(command) { payload in
        received.append(payload)
        return result
      }
    } run: { driver in
      try await body(driver)
    }
    return received
  }
}
