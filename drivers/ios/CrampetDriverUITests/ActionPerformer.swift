//
//  ActionPerformer.swift
//  CrampetDriverUITests
//
//  Created by Crampet contributors.
//

import CrampetDriver
import XCTest

/// Re-resolves the target by identity at action time and acts on the element itself
/// (docs/05-device-layer.md §1.1).
///
/// XCTest's input APIs block until the app is idle, so an action can run past `timeoutMs`; the
/// timeout bounds resolution and waiting, not XCTest's own idle wait.
@MainActor
struct ActionPerformer {
  private let clock = ContinuousClock()

  func perform(_ payload: ActPayload) async throws(DriverError) -> ActResult {
    let start = clock.now
    let deadline = start + .milliseconds(payload.timeoutMs)
    let app = try XCUIApplication.foreground(payload.appId)

    switch payload.target {
    case .point(let x, let y):
      try perform(payload.action, at: CGPoint(x: x, y: y), in: app)
      return ActResult(method: .point, resolvedFrame: nil, matches: 0, durationMs: elapsed(start))

    case .element(let query, _) where payload.action == .scrollIntoView:
      let target = try await scrollIntoView(query, in: app, deadline: deadline)
      return result(target, start)

    case .element(let query, let expectedFrame):
      let target = try await resolve(
        query, expectedFrame: expectedFrame, payload: payload, in: app, deadline: deadline)
      try await perform(payload.action, on: target, in: app, deadline: deadline)
      return result(target, start)
    }
  }

  // MARK: Resolution

  /// An element re-found by identity, and how it can be acted on.
  private struct Target {
    let element: XCUIElement
    let frame: CGRect
    let matches: Int
    let method: ActResult.Method
  }

  /// Finds exactly one element for `query` and waits (until `deadline`) for it to be actionable:
  /// hittable for the element API, or unoccluded for the coordinate fallback.
  private func resolve(
    _ query: ElementQuery, expectedFrame: Rect?, payload: ActPayload, in app: XCUIApplication,
    deadline: ContinuousClock.Instant
  ) async throws(DriverError) -> Target {
    let elements = try app.elements(matching: query)
    var lastError = DriverError(code: .targetNotFound, message: "No element matches \(query)")

    while true {
      let matches = elements.count
      if matches > 1, query.index == nil {
        throw DriverError(
          code: .targetAmbiguous, message: "\(matches) elements match \(query)",
          hint: "Add an index or a more specific attribute")
      }
      let element = elements.element(boundBy: query.index ?? 0)
      if matches > 0, element.exists {
        let frame = element.frame
        if let expectedFrame,
          frame.center.distance(to: expectedFrame.cgCenter) > payload.maxFrameDrift
        {
          throw DriverError(
            code: .targetMoved,
            message: "Element is at \(Rect(frame)), expected near \(expectedFrame)",
            hint: "Take a new snapshot")
        }
        // XCTest's `isHittable` misses some overlays (a sibling view drawn on top), so our own
        // check runs before every input, whichever path performs it.
        if let occluder = app.occluder(of: frame) {
          lastError = DriverError(
            code: .targetNotHittable, message: "Element is covered by \(occluder)",
            hint: "An overlay or system sheet may be showing; retry after it's gone")
        } else if element.isHittable {
          return Target(element: element, frame: frame, matches: matches, method: .element)
        } else if payload.allowCoordinateFallback {
          return Target(
            element: element, frame: frame, matches: matches, method: .coordinateAtResolvedFrame)
        } else {
          lastError = DriverError(
            code: .targetNotHittable, message: "Element is not hittable",
            hint: "Allow the coordinate fallback, or retry after the UI settles")
        }
      }
      if clock.now >= deadline { throw lastError }
      try? await Task.sleep(for: .milliseconds(100))
    }
  }

  /// Scrolls the nearest scroll container until `query` resolves to one hittable element:
  /// down first, then back up once the content stops moving.
  private func scrollIntoView(
    _ query: ElementQuery, in app: XCUIApplication, deadline: ContinuousClock.Instant
  ) async throws(DriverError) -> Target {
    let elements = try app.elements(matching: query)
    var scrollingDown = true
    var previous: String?

    while true {
      let matches = elements.count
      if matches > 1, query.index == nil {
        throw DriverError(
          code: .targetAmbiguous, message: "\(matches) elements match \(query)",
          hint: "Add an index or a more specific attribute")
      }
      let element = elements.element(boundBy: query.index ?? 0)
      if matches > 0, element.exists, element.isHittable {
        return Target(element: element, frame: element.frame, matches: matches, method: .element)
      }
      guard clock.now < deadline, let container = app.scrollContainer else {
        throw DriverError(
          code: .targetNotFound, message: "No element matches \(query) after scrolling",
          hint: app.scrollContainer == nil ? "No scroll view on screen" : nil)
      }

      let signature = container.visibleContentSignature
      if signature == previous {
        // The content didn't move: we hit an end. Turn around once, then give up.
        guard scrollingDown else {
          throw DriverError(
            code: .targetNotFound, message: "No element matches \(query) in the scroll view")
        }
        scrollingDown = false
      }
      previous = signature
      try catching {
        if scrollingDown {
          container.swipeUp(velocity: .slow)
        } else {
          container.swipeDown(velocity: .slow)
        }
      }
    }
  }

  // MARK: Actions

  private func perform(
    _ action: ElementAction, on target: Target, in app: XCUIApplication,
    deadline: ContinuousClock.Instant
  ) async throws(DriverError) {
    let element = target.element
    let point = app.coordinate(at: target.frame.center)
    let byElement = target.method == .element

    switch action {
    case .tap:
      try catching { byElement ? element.tap() : point.tap() }
    case .doubleTap:
      try catching { byElement ? element.doubleTap() : point.doubleTap() }
    case .longPress(let durationMs):
      let duration = Double(durationMs) / 1000
      try catching {
        byElement ? element.press(forDuration: duration) : point.press(forDuration: duration)
      }
    case .typeText(let text, let replace):
      try await focus(target, in: app, deadline: deadline)
      if replace { try clear(target, in: app) }
      try catching { app.typeText(text) }
    case .clear:
      try await focus(target, in: app, deadline: deadline)
      try clear(target, in: app)
    case .scrollIntoView:
      break  // Handled before resolution.
    }
  }

  private func perform(_ action: ElementAction, at point: CGPoint, in app: XCUIApplication)
    throws(DriverError)
  {
    let coordinate = app.coordinate(at: point)
    switch action {
    case .tap: try catching { coordinate.tap() }
    case .doubleTap: try catching { coordinate.doubleTap() }
    case .longPress(let durationMs):
      try catching { coordinate.press(forDuration: Double(durationMs) / 1000) }
    case .typeText, .clear, .scrollIntoView:
      throw DriverError(
        code: .invalidArguments, message: "\(action) needs an element target, not a point")
    }
  }

  /// Taps the field (the usual XCTest way; a tap that starts editing a single-line field puts the
  /// caret at the end, and `clear` checks the result anyway) and waits for the keyboard. A
  /// hardware keyboard hides the software one, so a missing keyboard isn't fatal: typing then
  /// fails with `NOT_FOCUSED` if the field really has no focus.
  private func focus(_ target: Target, in app: XCUIApplication, deadline: ContinuousClock.Instant)
    async throws(DriverError)
  {
    try catching {
      if target.method == .element {
        target.element.tap()
      } else {
        app.coordinate(at: target.frame.center).tap()
      }
    }

    let keyboardDeadline = min(deadline, clock.now + .seconds(1))
    while !app.keyboards.firstMatch.exists, clock.now < keyboardDeadline {
      try? await Task.sleep(for: .milliseconds(50))
    }
  }

  /// Deletes the field's text from the end and checks it's empty. Secure fields report one
  /// bullet per character, so the count still works.
  private func clear(_ target: Target, in app: XCUIApplication) throws(DriverError) {
    for _ in 0..<2 {
      let length = target.element.editableTextLength
      if length == 0 { return }
      let deletes = String(repeating: XCUIKeyboardKey.delete.rawValue, count: length)
      try catching { app.typeText(deletes) }
    }
    if target.element.editableTextLength > 0 {
      throw DriverError(
        code: .notFocused, message: "Couldn't clear the field",
        hint: "The field may not have keyboard focus")
    }
  }

  // MARK: Helpers

  private func result(_ target: Target, _ start: ContinuousClock.Instant) -> ActResult {
    ActResult(
      method: target.method, resolvedFrame: Rect(target.frame), matches: target.matches,
      durationMs: elapsed(start))
  }

  private func elapsed(_ start: ContinuousClock.Instant) -> Int {
    (clock.now - start).milliseconds
  }
}

/// Runs an XCTest call, turning the Objective-C exception it may raise into a `DriverError`
/// instead of a crashed driver.
@MainActor
func catching(_ body: () -> Void) throws(DriverError) {
  guard let exception = CRDCatchException(body) else { return }
  let reason = exception.reason ?? exception.name.rawValue
  let code: DriverError.Code =
    reason.localizedCaseInsensitiveContains("focus") ? .notFocused : .xctestException
  throw DriverError(code: code, message: reason)
}

@MainActor
extension XCUIApplication {
  /// The app, or `APP_NOT_RUNNING` unless it's in the foreground.
  static func foreground(_ appId: String) throws(DriverError) -> XCUIApplication {
    let app = XCUIApplication(bundleIdentifier: appId)
    guard app.state == .runningForeground else {
      throw DriverError(code: .appNotRunning, message: "\(appId) is not in the foreground")
    }
    return app
  }

  /// The elements matching `query` exactly (docs/05-device-layer.md §1.1).
  fileprivate func elements(matching query: ElementQuery) throws(DriverError) -> XCUIElementQuery {
    var type = XCUIElement.ElementType.any
    if let wireType = query.elementType {
      guard let known = XCUIElement.ElementType(wireType: wireType) else {
        throw DriverError(code: .invalidArguments, message: "Unknown element type '\(wireType)'")
      }
      type = known
    }

    var predicates: [NSPredicate] = []
    if let identifier = query.identifier {
      predicates.append(NSPredicate(format: "identifier == %@", identifier))
    }
    if let label = query.label {
      predicates.append(NSPredicate(format: "label == %@", label))
    }
    if let text = query.text {
      predicates.append(
        NSPredicate(
          format: "title == %@ OR (elementType == %d AND label == %@)", text,
          XCUIElement.ElementType.staticText.rawValue, text))
    }

    let elements = descendants(matching: type)
    return predicates.isEmpty
      ? elements : elements.matching(NSCompoundPredicate(andPredicateWithSubpredicates: predicates))
  }

  /// A coordinate at a point in screen coordinates.
  fileprivate func coordinate(at point: CGPoint) -> XCUICoordinate {
    coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: point.x, dy: point.y))
  }

  /// The first hittable table, collection view or scroll view: what a swipe would scroll.
  fileprivate var scrollContainer: XCUIElement? {
    for type in [XCUIElement.ElementType.collectionView, .table, .scrollView] {
      let container = descendants(matching: type).firstMatch
      if container.exists, container.isHittable { return container }
    }
    return nil
  }

  /// True unless the element (or its content) is what's on top at its centre: false for a toast,
  /// sheet or system alert over it, and when the snapshot doesn't show it at all (a system sheet
  /// such as "Save Password?" can hide the whole app). No input may land on something else.
  fileprivate func occluder(of frame: CGRect) -> String? {
    if SnapshotReader.springboard.alerts.count > 0 { return "a system alert" }
    guard let root = try? snapshot() else { return "an unreadable snapshot" }
    guard let top = root.topmostElement(at: frame.center, target: frame) else {
      return "nothing visible (the app may be hidden by a system sheet)"
    }
    if frame.insetBy(dx: -1, dy: -1).contains(top.frame) { return nil }
    return "\(top.elementType.wireType) id=\(top.identifier) label=\(top.label) \(Rect(top.frame))"
  }
}

@MainActor
extension XCUIElement {
  /// Characters in a text field, ignoring a placeholder shown as its value when empty.
  fileprivate var editableTextLength: Int {
    guard let text = value as? String, text != placeholderValue else { return 0 }
    return text.count
  }

  /// Labels and positions of the first few texts inside: if a swipe doesn't change it, the
  /// content didn't move.
  fileprivate var visibleContentSignature: String? {
    guard let snapshot = try? snapshot() else { return nil }
    return snapshot.texts.prefix(4).map { "\($0.label)@\(Int($0.frame.minY))" }
      .joined(separator: "|")
  }
}

@MainActor
extension XCUIElementSnapshot {
  /// The element drawn on top at `point` (the centre of `target`), if any. Later siblings are
  /// drawn on top, so children are searched in reverse. Leaves count, and so does the target
  /// itself; other containers are transparent wherever none of their children are (SwiftUI lays
  /// full-screen toolbar hosts over the app), and so are anonymous elements (`other`/`group`
  /// without identifier or label).
  fileprivate func topmostElement(at point: CGPoint, target: CGRect) -> (
    any XCUIElementSnapshot
  )? {
    guard frame.contains(point) else { return nil }
    for child in children.reversed() {
      if let hit = child.topmostElement(at: point, target: target) { return hit }
    }
    guard children.isEmpty || frame.isAlmostEqual(to: target) else { return nil }
    switch elementType {
    case .application, .window: return nil
    case .other, .group:
      return identifier.isEmpty && label.isEmpty ? nil : self
    default: return self
    }
  }

  /// Static texts and cells in tree order.
  fileprivate var texts: [any XCUIElementSnapshot] {
    let own: [any XCUIElementSnapshot] =
      (elementType == .staticText || elementType == .cell) && !label.isEmpty ? [self] : []
    return own + children.flatMap(\.texts)
  }
}

extension CGRect {
  var center: CGPoint { CGPoint(x: midX, y: midY) }

  fileprivate func isAlmostEqual(to other: CGRect) -> Bool {
    abs(minX - other.minX) < 1 && abs(minY - other.minY) < 1 && abs(width - other.width) < 1
      && abs(height - other.height) < 1
  }
}

extension Rect {
  fileprivate var cgCenter: CGPoint { CGPoint(x: x + width / 2, y: y + height / 2) }
}

extension CGPoint {
  fileprivate func distance(to other: CGPoint) -> Double {
    hypot(x - other.x, y - other.y)
  }
}
