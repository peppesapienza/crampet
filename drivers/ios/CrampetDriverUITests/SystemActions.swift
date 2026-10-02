//
//  SystemActions.swift
//  CrampetDriverUITests
//
//  Created by Crampet contributors.
//

import CrampetDriver
import XCTest

/// Commands outside the app's element tree: system alerts, raw swipes, hardware buttons, the
/// keyboard and screenshots.
@MainActor
struct SystemActions {
  private let clock = ContinuousClock()
  private var springboard: XCUIApplication { SnapshotReader.springboard }

  /// Alert-style prompts: system (SpringBoard) alerts such as permission prompts, then, when
  /// `appId` is given, alerts and sheets inside that app (e.g. the system's "Save Password?"
  /// sheet, which is presented in the app's own tree).
  func alert(_ payload: AlertPayload) async throws(DriverError) -> AlertResult {
    let deadline = clock.now + .milliseconds(payload.timeoutMs)
    var prompt = self.prompt(in: payload.appId)
    while prompt == nil, clock.now < deadline {
      try? await Task.sleep(for: .milliseconds(100))
      prompt = self.prompt(in: payload.appId)
    }
    guard let alert = prompt, let info = alert.alertInfo else {
      if case .get = payload.action { return AlertResult(alert: nil) }
      throw DriverError(code: .alertNotFound, message: "No alert or prompt is showing")
    }
    if payload.action != .get { await waitUntilSettled(alert) }

    let label: String
    switch payload.action {
    case .get:
      return AlertResult(alert: info)
    case .accept:
      label = info.buttons.first(where: Self.acceptLabels.contains) ?? info.buttons.last ?? ""
    case .dismiss:
      label = info.buttons.first(where: Self.dismissLabels.contains) ?? info.buttons.first ?? ""
    case .tapButton(let wanted):
      label = wanted
    }
    let button = alert.buttons[label]
    guard button.exists else {
      throw DriverError(
        code: .targetNotFound, message: "The alert has no \"\(label)\" button",
        hint: "Buttons: \(info.buttons.joined(separator: ", "))")
    }
    try catching { button.tap() }
    // Some prompts (e.g. "Save Password?") run in another process and can ignore a tap that
    // lands while they're still appearing: check it went away, then retry once at the button's
    // frame, resolved just now inside the prompt.
    if await stillShowing(alert) {
      let frame = button.frame
      try catching {
        springboard.coordinate(withNormalizedOffset: .zero)
          .withOffset(CGVector(dx: frame.midX, dy: frame.midY)).tap()
      }
      if await stillShowing(alert) {
        throw DriverError(
          code: .xctestException, message: "The \"\(label)\" tap didn't dismiss the prompt",
          hint: info.title)
      }
    }
    return AlertResult(alert: info)
  }

  /// Waits (up to 1.5 s) until the prompt stops moving. Prompts drawn by another process (e.g.
  /// "Save Password?") are outside XCTest's wait-for-idle, and a tap during their appear
  /// animation is dropped.
  private func waitUntilSettled(_ prompt: XCUIElement) async {
    let deadline = clock.now + .milliseconds(1500)
    var previous = prompt.frame
    while clock.now < deadline {
      try? await Task.sleep(for: .milliseconds(100))
      let frame = prompt.frame
      if frame == previous, prompt.buttons.firstMatch.isHittable { return }
      previous = frame
    }
  }

  /// Whether `prompt` is still on screen after up to 1.5 s.
  private func stillShowing(_ prompt: XCUIElement) async -> Bool {
    let deadline = clock.now + .milliseconds(1500)
    while prompt.exists {
      guard clock.now < deadline else { return true }
      try? await Task.sleep(for: .milliseconds(100))
    }
    return false
  }

  /// The first alert-style prompt showing: system alerts first, then the app's alerts and sheets.
  private func prompt(in appId: String?) -> XCUIElement? {
    var queries = [springboard.alerts]
    if let appId {
      let app = XCUIApplication(bundleIdentifier: appId)
      queries += [app.alerts, app.sheets]
    }
    return queries.lazy.map(\.firstMatch).first { $0.exists }
  }

  /// A raw drag between two screen points, for gestures with no element (e.g. pull to refresh).
  func swipe(_ payload: SwipePayload) throws(DriverError) {
    let origin = springboard.coordinate(withNormalizedOffset: .zero)
    let from = origin.withOffset(CGVector(dx: payload.from.x, dy: payload.from.y))
    let to = origin.withOffset(CGVector(dx: payload.to.x, dy: payload.to.y))
    let distance = hypot(payload.to.x - payload.from.x, payload.to.y - payload.from.y)
    let seconds = max(Double(payload.durationMs), 1) / 1000
    try catching {
      from.press(
        forDuration: 0.05, thenDragTo: to,
        withVelocity: XCUIGestureVelocity(rawValue: distance / seconds),
        thenHoldForDuration: 0)
    }
  }

  func press(_ payload: ButtonPayload) throws(DriverError) {
    switch payload.button {
    case .home:
      try catching { XCUIDevice.shared.press(.home) }
    case .back:
      throw DriverError(code: .unsupported, message: "iOS has no back button")
    case .volumeUp, .volumeDown:
      #if targetEnvironment(simulator)
        throw DriverError(code: .unsupported, message: "Volume buttons need a real device")
      #else
        let button: XCUIDevice.Button = payload.button == .volumeUp ? .volumeUp : .volumeDown
        try catching { XCUIDevice.shared.press(button) }
      #endif
    }
  }

  /// Dismisses the keyboard through a button meant for it (a "Done"-style key or toolbar item).
  /// It never presses Return, which could submit a form.
  func hideKeyboard(_ payload: AppPayload) throws(DriverError) {
    let app = try XCUIApplication.foreground(payload.appId)
    let keyboard = app.keyboards.firstMatch
    guard keyboard.exists else { return }
    for label in Self.hideKeyboardLabels {
      for button in [keyboard.buttons[label], app.toolbars.buttons[label]]
      where button.exists && button.isHittable {
        try catching { button.tap() }
        return
      }
    }
    throw DriverError(
      code: .unsupported, message: "This keyboard has no button that only dismisses it",
      hint: "Tap outside the field, or use the app's own Done button")
  }

  func screenshot() -> ScreenshotResult {
    ScreenshotResult(png: XCUIScreen.main.screenshot().pngRepresentation)
  }

  private static let acceptLabels: Set = [
    "Allow", "Allow While Using App", "Allow Once", "OK", "Continue", "Allow Full Access",
  ]
  private static let dismissLabels: Set = [
    "Don’t Allow", "Don't Allow", "Cancel", "Not Now", "Close",
  ]
  private static let hideKeyboardLabels = ["Hide keyboard", "Dismiss keyboard", "Done"]
}

@MainActor
extension XCUIElement {
  /// Title, message and button labels of an alert, read from one snapshot.
  fileprivate var alertInfo: AlertInfo? {
    guard let snapshot = try? snapshot() else { return nil }
    let texts = snapshot.descendants(ofType: .staticText).map(\.label).filter { !$0.isEmpty }
    let title = snapshot.label.isEmpty ? texts.first : snapshot.label
    return AlertInfo(
      title: title,
      message: texts.filter { $0 != title }.joined(separator: "\n").nilIfEmpty,
      buttons: snapshot.descendants(ofType: .button).map(\.label)
    )
  }
}

@MainActor
extension XCUIElementSnapshot {
  fileprivate func descendants(ofType type: XCUIElement.ElementType) -> [any XCUIElementSnapshot] {
    children.flatMap { child in
      (child.elementType == type ? [child] : []) + child.descendants(ofType: type)
    }
  }
}
