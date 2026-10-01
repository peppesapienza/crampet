//
//  ActionPerformer.swift
//  CrampetDriverUITests
//
//  Created by Crampet contributors.
//

import CrampetDriver
import XCTest

/// Re-resolves the target by identity at action time and acts on the element itself
/// (docs/05-device-layer.md §1.1). Slice 1 implements `tap` only.
@MainActor
struct ActionPerformer {
  private let clock = ContinuousClock()

  func perform(_ payload: ActPayload) async throws(DriverError) -> ActResult {
    let start = clock.now
    let app = XCUIApplication(bundleIdentifier: payload.appId)
    guard app.state == .runningForeground else {
      throw DriverError(code: .appNotRunning, message: "\(payload.appId) is not in the foreground")
    }
    guard case .tap = payload.action else {
      throw DriverError(code: .unsupported, message: "Only tap is implemented in slice 1")
    }

    switch payload.target {
    case .point(let x, let y):
      app.tap(at: CGPoint(x: x, y: y))
      return ActResult(method: .point, resolvedFrame: nil, matches: 0, durationMs: elapsed(start))

    case .element(let query, let expectedFrame):
      let elements = try app.elements(matching: query)
      let deadline = start + .milliseconds(payload.timeoutMs)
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
          if element.isHittable {
            element.tap()
            return ActResult(
              method: .element, resolvedFrame: Rect(frame), matches: matches,
              durationMs: elapsed(start))
          }
          if payload.allowCoordinateFallback, !isOccluded(frame, in: app) {
            app.tap(at: frame.center)
            return ActResult(
              method: .coordinateAtResolvedFrame, resolvedFrame: Rect(frame), matches: matches,
              durationMs: elapsed(start))
          }
          lastError = DriverError(
            code: .targetNotHittable, message: "Element is covered or not hittable",
            hint: "An overlay may be showing; retry after it's gone")
        }
        if clock.now >= deadline { throw lastError }
        try? await Task.sleep(for: .milliseconds(100))
      }
    }
  }

  /// True when something other than the element (or its content) is on top at its centre,
  /// e.g. a toast, sheet or system alert. The coordinate fallback must never tap through it.
  private func isOccluded(_ frame: CGRect, in app: XCUIApplication) -> Bool {
    if SnapshotReader.springboard.alerts.count > 0 { return true }
    guard let root = try? app.snapshot() else { return true }
    guard let top = root.topmostElement(at: frame.center) else { return false }
    return !frame.insetBy(dx: -1, dy: -1).contains(top.frame)
  }

  private func elapsed(_ start: ContinuousClock.Instant) -> Int {
    (clock.now - start).milliseconds
  }
}

@MainActor
extension XCUIApplication {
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

  /// Taps a point in screen coordinates.
  fileprivate func tap(at point: CGPoint) {
    coordinate(withNormalizedOffset: .zero)
      .withOffset(CGVector(dx: point.x, dy: point.y))
      .tap()
  }
}

@MainActor
extension XCUIElementSnapshot {
  /// The element drawn on top at `point`, if any. Later siblings are drawn on top, so children
  /// are searched in reverse. Anonymous containers (`other`/`group` without identifier or label)
  /// don't count as occluders.
  fileprivate func topmostElement(at point: CGPoint) -> (any XCUIElementSnapshot)? {
    guard frame.contains(point) else { return nil }
    for child in children.reversed() {
      if let hit = child.topmostElement(at: point) { return hit }
    }
    switch elementType {
    case .application, .window: return nil
    case .other, .group:
      return identifier.isEmpty && label.isEmpty ? nil : self
    default: return self
    }
  }
}

extension CGRect {
  fileprivate var center: CGPoint { CGPoint(x: midX, y: midY) }
}

extension Rect {
  fileprivate var cgCenter: CGPoint { CGPoint(x: x + width / 2, y: y + height / 2) }
}

extension CGPoint {
  fileprivate func distance(to other: CGPoint) -> Double {
    hypot(x - other.x, y - other.y)
  }
}
