import CrampetDriver
import CrampetPrimitives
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
    XCTestIssues.discardPending()
    let result = try await handleAlert(payload)
    try XCTestIssues.throwPending()
    return result
  }

  private func handleAlert(_ payload: AlertPayload) async throws(DriverError) -> AlertResult {
    let deadline = clock.now + .milliseconds(payload.timeoutMs)
    var prompt = self.prompt(in: payload.appId)
    while prompt == nil, clock.now < deadline {
      try? await Task.sleep(for: .milliseconds(100))
      prompt = self.prompt(in: payload.appId)
    }
    guard let alert = prompt, let shown = alert.promptIdentity else {
      if case .get = payload.action { return AlertResult(alert: nil) }
      throw DriverError(code: .alertNotFound, message: "No alert or prompt is showing")
    }
    if payload.action != .get { await waitUntilSettled(alert) }
    // Read after settling: this is the prompt the tap is aimed at, and the one a retry may hit.
    let tapped = alert.promptIdentity ?? shown
    let info = tapped.info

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
    // SwiftUI alerts nest each button in another with the same label and identifier (iOS 27), so
    // the query finds both; the outer one comes first. Two separate buttons with one label refuse.
    guard info.buttons.count(where: { $0 == label }) <= 1 else {
      throw DriverError(
        code: .targetAmbiguous,
        message: "The alert has more than one \(label.debugDescription) button")
    }
    let button = alert.buttons[label].firstMatch
    guard button.exists else {
      throw DriverError(
        code: .targetNotFound, message: "The alert has no \(label.debugDescription) button",
        hint: "Buttons: \(info.buttons.joined(separator: ", "))")
    }
    try catching { button.tap() }
    // Some prompts (e.g. "Save Password?") run in another process and can ignore a tap: check
    // that this same prompt went away, and only if it's still the one showing, retry once at the
    // button's frame, read just now from that prompt. Another prompt that appears right after
    // the tap is never touched.
    if let same = await stillShowing(tapped, in: payload.appId) {
      guard let frame = same.promptButtonFrame(label) else {
        throw DriverError(
          code: .targetNotFound, message: "The prompt lost its \(label.debugDescription) button")
      }
      try catching { springboard.coordinate(at: frame.center).tap() }
      if await stillShowing(tapped, in: payload.appId) != nil {
        throw DriverError(
          code: .xctestException,
          message: "The \(label.debugDescription) tap didn't dismiss the prompt",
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

  /// The prompt identified by `identity` if it's still showing after 1.5 s; `nil` once it's gone
  /// or a different prompt has taken its place.
  private func stillShowing(_ identity: PromptIdentity, in appId: String?) async -> XCUIElement? {
    let deadline = clock.now + .milliseconds(1500)
    while let current = prompt(in: appId), current.promptIdentity?.isSame(as: identity) == true {
      guard clock.now < deadline else { return current }
      try? await Task.sleep(for: .milliseconds(100))
    }
    return nil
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
    let from = springboard.coordinate(at: CGPoint(x: payload.from.x, y: payload.from.y))
    let to = springboard.coordinate(at: CGPoint(x: payload.to.x, y: payload.to.y))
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

  /// Dismisses the keyboard through a button that only does that: the keyboard's own dismiss key
  /// (iPad), or a "Done"-style button on its input-accessory bar. It never presses Return (labelled
  /// "Done" when `returnKeyType` is `.done`), which could submit a form, nor a toolbar elsewhere in
  /// the app.
  ///
  /// A keyboard a field just brought up is still sliding in, its accessory bar not yet on top of it,
  /// so this first waits for it to settle on screen. XCUITest types like a hardware keyboard, so iOS
  /// may minimize the software keyboard below the screen after typing; it comes back within 0.5 s
  /// (measured), and one that stays minimized is `KEYBOARD_NOT_READY` rather than left as it is
  /// (D53).
  func hideKeyboard(_ payload: AppPayload) async throws(DriverError) {
    XCTestIssues.discardPending()
    let app = try XCUIApplication.foreground(payload.appId)
    let keyboard = app.keyboards.firstMatch
    guard let settled = await app.settledKeyboard(within: .seconds(5)) else {
      try XCTestIssues.throwPending()
      return
    }
    guard settled.onScreen else {
      throw DriverError(
        code: .keyboardNotReady,
        message: "The keyboard stayed minimized at \(Rect(settled.frame)) for 5 s",
        hint: """
          A hardware keyboard may be connected: turn off I/O > Keyboard > Connect Hardware \
          Keyboard in Simulator
          """)
    }
    let keyboardFrame = settled.frame

    let accessoryBars = app.toolbars.allElementsBoundByIndex.filter {
      $0.exists && $0.frame.isAccessoryBar(of: keyboardFrame)
    }
    let candidates =
      Self.dismissKeyLabels.map { keyboard.buttons[$0] }
      + accessoryBars.flatMap { bar in Self.accessoryLabels.map { bar.buttons[$0] } }
    if let button = candidates.first(where: { $0.exists && $0.isHittable }) {
      try catching { button.tap() }
      try XCTestIssues.throwPending()
      return
    }
    try XCTestIssues.throwPending()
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
  /// Keys on the keyboard itself that only dismiss it. Not "Done": that's the Return key.
  private static let dismissKeyLabels = ["Hide keyboard", "Dismiss keyboard"]
  private static let accessoryLabels = ["Done", "Hide keyboard", "Dismiss keyboard"]
}

/// What a prompt shows and where, read from one snapshot: enough to tell it apart from another
/// prompt that replaces it.
private struct PromptIdentity {
  let info: AlertResult.Alert
  let frame: CGRect

  /// Same texts and buttons, roughly the same place (it may still settle by a few points).
  func isSame(as other: PromptIdentity) -> Bool {
    info == other.info && abs(frame.midX - other.frame.midX) < 8
      && abs(frame.midY - other.frame.midY) < 8
  }
}

@MainActor
extension XCUIElement {
  /// Title, message, button labels and frame of an alert-style prompt, read from one snapshot.
  fileprivate var promptIdentity: PromptIdentity? {
    guard let snapshot = try? snapshot() else { return nil }
    let texts = snapshot.descendants(ofType: .staticText).map(\.label).filter { !$0.isEmpty }
    let title = snapshot.label.isEmpty ? texts.first : snapshot.label
    let info = AlertResult.Alert(
      title: title,
      message: texts.filter { $0 != title }.joined(separator: "\n").nilIfEmpty,
      buttons: snapshot.descendants(ofType: .button).map(\.label)
    )
    return PromptIdentity(info: info, frame: snapshot.frame)
  }

  /// The frame of this prompt's button labelled `label`, from a fresh snapshot.
  fileprivate func promptButtonFrame(_ label: String) -> CGRect? {
    guard let snapshot = try? snapshot() else { return nil }
    return snapshot.descendants(ofType: .button).first { $0.label == label }?.frame
  }
}

@MainActor
extension XCUIApplication {
  /// The keyboard's frame once it's entirely on screen and has stopped moving (it slides in for
  /// about a second on iOS 27), or where it is after `timeout`: below the screen when minimized, as
  /// after XCUITest's typing or with a hardware keyboard (D53). `nil` when there's none, or it goes.
  func settledKeyboard(within timeout: Duration) async -> (frame: CGRect, onScreen: Bool)? {
    let clock = ContinuousClock()
    let keyboard = keyboards.firstMatch
    let (screen, deadline) = (frame, clock.now + timeout)
    var previous: CGRect?
    while keyboard.exists {
      let frame = keyboard.frame
      let onScreen = screen.contains(frame)
      if onScreen, frame == previous || clock.now >= deadline { return (frame, true) }
      if clock.now >= deadline { return (frame, false) }
      previous = frame
      try? await Task.sleep(for: .milliseconds(100))
    }
    return nil
  }
}

extension CGRect {
  /// Whether this (a toolbar's frame) is the input-accessory bar of a keyboard at `keyboard`: as
  /// wide, with its bottom edge on the keyboard's top edge or just above it. iOS 27 floats
  /// SwiftUI's keyboard toolbar 17 pt above the keyboard (measured 2026-10-14); a toolbar
  /// elsewhere in the app ends far above the keyboard, or under it.
  fileprivate func isAccessoryBar(of keyboard: CGRect) -> Bool {
    (keyboard.minY - 24...keyboard.minY + 2).contains(maxY) && minX <= keyboard.minX + 1
      && maxX >= keyboard.maxX - 1
  }
}

@MainActor
extension XCUIElementSnapshot {
  /// The outermost descendants of `type`: it doesn't look inside a match, so a SwiftUI alert's
  /// button nested in a button with the same label counts once.
  fileprivate func descendants(ofType type: XCUIElement.ElementType) -> [any XCUIElementSnapshot] {
    children.flatMap { child in
      child.elementType == type ? [child] : child.descendants(ofType: type)
    }
  }
}
