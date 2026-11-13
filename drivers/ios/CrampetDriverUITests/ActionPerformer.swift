import CrampetDriver
import CrampetPrimitives
import XCTest

/// Re-resolves the target by identity at action time and acts on the element itself
/// (docs/device-layer/interfaces.md §1.1).
///
/// XCTest's input APIs block until the app is idle, so an action can run past `timeoutMs`; the
/// timeout bounds resolution and waiting, not XCTest's own idle wait.
@MainActor
struct ActionPerformer {
  private let clock = ContinuousClock()

  /// Fails with the first XCTest issue recorded on the way, if any (`XCTestIssues`).
  func perform(_ payload: ActPayload) async throws(DriverError) -> ActResult {
    XCTestIssues.discardPending()
    let result = try await act(payload)
    try XCTestIssues.throwPending()
    return result
  }

  private func act(_ payload: ActPayload) async throws(DriverError) -> ActResult {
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
  /// uncovered, then hittable for the element API, or not hittable but allowed the coordinate
  /// fallback. A target whose centre is under the screen's bars or off screen is scrolled clear
  /// first (D63); any other cover is waited out.
  private func resolve(
    _ query: ElementQuery, expectedFrame: Rect?, payload: ActPayload, in app: XCUIApplication,
    deadline: ContinuousClock.Instant
  ) async throws(DriverError) -> Target {
    let spec = try XCUIQuerySpec(query)
    let elements = spec.elements(in: app)
    var lastError = DriverError(code: .targetNotFound, message: "No element matches \(query)")
    var scrolls = 0

    while true {
      // One snapshot per attempt answers what took a query each (15–60 ms a round trip, measured):
      // the matches, the target's frame, the screen's, the bars and what covers the target.
      let root = try? app.snapshot()
      let found: (frame: CGRect, matches: Int)? =
        if let root {
          try spec.single(in: root, for: query)
        } else {
          try elements.single(at: query.index, for: query).map {
            (frame: $0.element.frame, matches: $0.matches)
          }
        }
      if let (frame, matches) = found {
        // Not resolved until used: XCTest finds it again for `isHittable` and for the input.
        let element = elements.element(boundBy: query.index ?? 0)
        // Only the host's snapshot can have moved it: after our own scroll it's meant to.
        if scrolls == 0, let expectedFrame,
          frame.center.distance(to: expectedFrame.cgCenter) > payload.maxFrameDrift
        {
          throw DriverError(
            code: .targetMoved,
            message: "Element is at \(Rect(frame)), expected near \(expectedFrame)",
            hint: "Take a new snapshot")
        }
        // XCTest's `isHittable` misses some overlays (a sibling view drawn on top), so our own
        // check runs before every input, whichever path performs it. A snapshot can't answer
        // `isHittable` itself: it has no hit point.
        let hittable = element.isHittable
        let cover: DriverError? =
          if !hittable, !payload.allowCoordinateFallback {
            DriverError(
              code: .targetNotHittable, message: "Element is not hittable",
              hint: "Allow the coordinate fallback, or retry after the UI settles")
          } else if let occluder = occluder(of: frame, in: root) {
            DriverError(
              code: .targetNotHittable, message: "Element is covered by \(occluder)",
              hint: "An overlay or system sheet may be showing; retry after it's gone")
          } else {
            nil
          }
        guard let cover else {
          return Target(
            element: element, frame: frame, matches: matches,
            method: hittable ? .element : .coordinateAtResolvedFrame)
        }
        lastError = cover
        if scrolls < 4, let root, try app.scrollClear(frame, spec: spec, root: root) {
          scrolls += 1
          continue
        }
      }
      if clock.now >= deadline { throw lastError }
      try? await Task.sleep(for: .milliseconds(100))
    }
  }

  /// What covers the element at `frame`, `nil` when nothing does: something in the app
  /// (`XCUIElementSnapshot.cover(of:)`) or a system alert, or nothing when the app can't be read.
  /// SpringBoard is another process, so its alerts take their own query, made only once the app
  /// itself looks clear.
  private func occluder(of frame: CGRect, in root: (any XCUIElementSnapshot)?) -> String? {
    guard let root else { return "an unreadable snapshot" }
    if let cover = root.cover(of: frame) { return cover }
    return SnapshotReader.springboard.alerts.firstMatch.exists ? "a system alert" : nil
  }

  /// Scrolls the container that holds (or most likely holds) the target until `query` resolves
  /// to one hittable element: down first, then back up once the content stops moving.
  private func scrollIntoView(
    _ query: ElementQuery, in app: XCUIApplication, deadline: ContinuousClock.Instant
  ) async throws(DriverError) -> Target {
    let spec = try XCUIQuerySpec(query)
    let elements = spec.elements(in: app)
    var scrollingDown = true
    var previous: String?
    var container: XCUIElement?  // Picked once; picked again only if it goes away.

    while true {
      if let (element, matches) = try elements.single(at: query.index, for: query),
        element.isHittable
      {
        return Target(element: element, frame: element.frame, matches: matches, method: .element)
      }
      if container?.exists != true { container = app.scrollContainer(for: spec) }
      guard clock.now < deadline, let container else {
        throw DriverError(
          code: .targetNotFound, message: "No element matches \(query) after scrolling",
          hint: container == nil ? "No hittable scroll view on screen" : nil)
      }

      // `nil` means the content couldn't be read: unknown, never "didn't move".
      let signature = container.visibleContentSignature
      if let signature, signature == previous {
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
    _ action: ActPayload.Action, on target: Target, in app: XCUIApplication,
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
      if replace { try clear(target) }
      // Into the element: XCTest refuses unless it (or a descendant) has keyboard focus.
      try catching { element.typeText(text) }
      await waitForKeyboard(in: app)
    case .clear:
      try await focus(target, in: app, deadline: deadline)
      try clear(target)
      await waitForKeyboard(in: app)
    case .scrollIntoView:
      break  // Handled before resolution.
    }
  }

  private func perform(_ action: ActPayload.Action, at point: CGPoint, in app: XCUIApplication)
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

  /// Taps the field until it has keyboard focus itself, tapping again each second it doesn't take
  /// it; `NOT_FOCUSED` past `deadline` (given at least a second). It waits for the field's focus, not
  /// for a keyboard: the previous field's may still be up, and a minimized one never shows (#88).
  private func focus(_ target: Target, in app: XCUIApplication, deadline: ContinuousClock.Instant)
    async throws(DriverError)
  {
    let field = target.element
    let giveUp = max(deadline, clock.now + .seconds(1))
    while !field.holdsKeyboardFocus {
      guard clock.now < giveUp else {
        throw DriverError(
          code: .notFocused, message: "The field didn't take keyboard focus",
          hint: "It may not be editable, or something else keeps the focus")
      }
      try catching {
        if target.method == .element {
          field.tap()
        } else {
          app.coordinate(at: target.frame.center).tap()
        }
      }
      let retap = min(giveUp, clock.now + .seconds(1))
      while !field.holdsKeyboardFocus, clock.now < retap {
        try? await Task.sleep(for: .milliseconds(50))
      }
    }
  }

  /// Waits up to 3 s for the keyboard to settle on screen after typing. XCUITest types like a
  /// hardware keyboard, so iOS minimizes the software keyboard below the screen, then brings it back
  /// 0.8–1.2 s later, moving the layout: the next tap's target could move from under the touch
  /// before it lifted, and the app ignored the tap (3 in 15 sign-ins, #149). One that stays
  /// minimized (a hardware keyboard) is left as it is: the typing worked.
  private func waitForKeyboard(in app: XCUIApplication) async {
    _ = await app.settledKeyboard(within: .seconds(3))
  }

  /// Empties the focused field and checks it's empty. The tap that focused it may have put the
  /// caret anywhere, so it selects all (⌘A) and deletes; if text is left (e.g. no selection
  /// support), it deletes one character per remaining character. Secure fields report one bullet
  /// per character, so the count still works.
  private func clear(_ target: Target) throws(DriverError) {
    let field = target.element
    if field.editableTextLength == 0 { return }
    try catching {
      field.typeKey("a", modifierFlags: .command)
      field.typeText(XCUIKeyboardKey.delete.rawValue)
    }
    let remaining = field.editableTextLength
    if remaining > 0 {
      try catching {
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: remaining))
      }
    }

    let left = field.editableTextLength
    guard left > 0 else { return }
    guard field.holdsKeyboardFocus else {
      throw DriverError(
        code: .notFocused, message: "Couldn't clear the field: it lost keyboard focus")
    }
    throw DriverError(
      code: .internal, message: "Couldn't clear the field: \(left) characters left",
      hint: "The field has focus but ignored select-all and delete")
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

/// Runs an XCTest call, turning the first issue it records (e.g. a tap on an element that
/// vanished) into a `DriverError` instead of a silent success; see `XCTestIssues`. XCTest reports
/// failed interactions as issues, not Objective-C exceptions, so none are caught.
@MainActor
func catching(_ body: () -> Void) throws(DriverError) {
  let (_, issues) = XCTestIssues.capturing(body)
  guard let reason = issues.first else { return }
  let code: DriverError.Code =
    reason.localizedCaseInsensitiveContains("focus") ? .notFocused : .xctestException
  throw DriverError(code: code, message: reason)
}

/// How an `ElementQuery` maps onto XCTest: an element type and an exact-match predicate
/// (docs/device-layer/interfaces.md §1.1).
private struct XCUIQuerySpec {
  let type: XCUIElement.ElementType
  let predicate: NSPredicate?

  init(_ query: ElementQuery) throws(DriverError) {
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
    self.type = type
    self.predicate =
      predicates.isEmpty ? nil : NSCompoundPredicate(andPredicateWithSubpredicates: predicates)
  }

  /// The matching descendants of `root`.
  @MainActor
  func elements(in root: XCUIElement) -> XCUIElementQuery {
    let elements = root.descendants(matching: type)
    return predicate.map(elements.matching) ?? elements
  }

  /// The frame of the one element `elements(in:)` resolves to for `query`, read from the app's
  /// snapshot instead: same refusals as `XCUIElementQuery.single`, without its round trips. The
  /// input still goes through the query, so both must pick the same element: the same predicate
  /// runs on each descendant, in tree order (the order XCTest binds indexes in, as the host's
  /// `Snapshot.query(for:)` assumes too).
  @MainActor
  func single(in root: any XCUIElementSnapshot, for query: ElementQuery) throws(DriverError)
    -> (frame: CGRect, matches: Int)?
  {
    let frames = root.descendants.filter(matches).map(\.frame)
    return try query.position(among: frames.count).map { (frames[$0], frames.count) }
  }

  /// `predicate` reads `identifier`, `label`, `title` and `elementType`, all `XCUIElementAttributes`
  /// that XCTest's own queries read off a snapshot the same way.
  @MainActor
  private func matches(_ snapshot: any XCUIElementSnapshot) -> Bool {
    (type == .any || snapshot.elementType == type) && predicate?.evaluate(with: snapshot) != false
  }
}

extension ElementQuery {
  /// Which of `matches` elements the query identifies (`index` picks among several); `nil` when
  /// there's none (or `index` is out of range). Several matches without an index are
  /// `TARGET_AMBIGUOUS`: the driver never guesses.
  fileprivate func position(among matches: Int) throws(DriverError) -> Int? {
    if matches > 1, index == nil {
      throw DriverError(
        code: .targetAmbiguous, message: "\(matches) elements match \(self)",
        hint: "Add an index or a more specific attribute")
    }
    let index = index ?? 0
    return (0..<matches).contains(index) ? index : nil
  }
}

@MainActor
extension XCUIElementQuery {
  /// The one element these matches identify, with the match count (`ElementQuery.position`).
  fileprivate func single(at index: Int?, for query: ElementQuery) throws(DriverError)
    -> (element: XCUIElement, matches: Int)?
  {
    let matches = count
    return try query.position(among: matches).map { (element(boundBy: $0), matches) }
  }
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

  func coordinate(at point: CGPoint) -> XCUICoordinate {
    coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: point.x, dy: point.y))
  }

  /// What a swipe should scroll to reach `spec`'s element: the innermost hittable table,
  /// collection or scroll view that already contains it (it exists but is offscreen), otherwise
  /// the largest hittable one, preferring vertical containers.
  fileprivate func scrollContainer(for spec: XCUIQuerySpec) -> XCUIElement? {
    let containers = [XCUIElement.ElementType.collectionView, .table, .scrollView]
      .flatMap { descendants(matching: $0).allElementsBoundByIndex }
      .filter { $0.exists && $0.isHittable }
      .map { (element: $0, frame: $0.frame) }
    let area = { (frame: CGRect) in frame.width * frame.height }

    let enclosing = containers.filter { spec.elements(in: $0.element).count > 0 }
    if let innermost = enclosing.min(by: { area($0.frame) < area($1.frame) }) {
      return innermost.element
    }
    let vertical = containers.filter { $0.frame.height >= $0.frame.width }
    return (vertical.isEmpty ? containers : vertical)
      .max(by: { area($0.frame) < area($1.frame) })?.element
  }

  /// Drags the scroll view holding the element at `frame` just far enough to bring it between
  /// the bars at the screen's top and bottom edges (navigation bar, tab bar, toolbar), when its
  /// centre is under one of them or off screen; returns whether it dragged. The drag holds at its
  /// end, so the content doesn't coast on (D63). `root` is the app's snapshot `frame` was read from.
  fileprivate func scrollClear(
    _ frame: CGRect, spec: XCUIQuerySpec, root: any XCUIElementSnapshot
  ) throws(DriverError) -> Bool {
    let margin: CGFloat = 8
    guard let clear = root.clearBand(for: frame), !(clear.minY...clear.maxY).contains(frame.midY),
      let container = scrollContainer(for: spec)
    else { return false }
    // Positive: the content moves up.
    let shift =
      if frame.midY > clear.maxY {
        frame.maxY - (clear.maxY - margin)
      } else {
        -((clear.minY + margin) - frame.minY)
      }
    let area = container.frame.intersection(clear).insetBy(dx: 0, dy: 20)
    guard !area.isNull, area.height > 0 else { return false }
    // Past touch slop, the content tracks the finger (12 pt covers the slop).
    let distance = min(abs(shift) + 12, area.height)
    let (from, to) =
      shift > 0
      ? (CGPoint(x: area.midX, y: area.maxY), CGPoint(x: area.midX, y: area.maxY - distance))
      : (CGPoint(x: area.midX, y: area.minY), CGPoint(x: area.midX, y: area.minY + distance))
    try catching {
      coordinate(at: from).press(
        forDuration: 0.05, thenDragTo: coordinate(at: to), withVelocity: .slow,
        thenHoldForDuration: 0.3)
    }
    return true
  }
}

@MainActor
extension XCUIElement {
  /// Whether it or a descendant has keyboard focus, as XCTest's `typeText` on it requires.
  /// `hasKeyboardFocus` is an undocumented element attribute, only read here: nothing private is
  /// called (D4).
  fileprivate var holdsKeyboardFocus: Bool {
    if value(forKey: "hasKeyboardFocus") as? Bool == true { return true }
    return descendants(matching: .any).matching(Self.hasKeyboardFocus).firstMatch.exists
  }

  private static let hasKeyboardFocus = NSPredicate(format: "hasKeyboardFocus == true")

  /// Characters in a text field, ignoring a placeholder shown as its value when empty.
  fileprivate var editableTextLength: Int {
    guard let text = value as? String, text != placeholderValue else { return 0 }
    return text.count
  }

  /// Labels, identifiers and positions of the first few labelled or identified leaves inside
  /// (texts, cells, buttons, images…): if a swipe doesn't change it, the content didn't move.
  /// `nil` when there's nothing to compare (unreadable, or no such leaves).
  fileprivate var visibleContentSignature: String? {
    guard let snapshot = try? snapshot() else { return nil }
    let leaves = snapshot.namedLeaves.prefix(6)
    guard !leaves.isEmpty else { return nil }
    return leaves.map { "\($0.identifier)|\($0.label)@\(Int($0.frame.minY))" }
      .joined(separator: ";")
  }
}

@MainActor
extension XCUIElementSnapshot {
  /// Everything under it, in tree order.
  fileprivate var descendants: [any XCUIElementSnapshot] {
    children.flatMap { [$0] + $0.descendants }
  }

  /// On the app's snapshot: `nil` when nothing but the element at `target` (and its content) is at
  /// its centre; otherwise what is: a toast, sheet or tab bar over it, or nothing when the snapshot
  /// doesn't show it (a system sheet such as "Save Password?" can hide the whole app). No input may
  /// land on something else.
  ///
  /// The tree can't say which of two overlapping elements is drawn on top (SwiftUI orders it by
  /// position, not z-order), so any other element there counts as covering the target: a false
  /// refusal is recoverable, a wrong tap isn't. Its content is what the tree puts under it, not
  /// what fits in its frame: a tab's icon fits in a list row scrolled under the tab bar (#126).
  fileprivate func cover(of target: CGRect) -> String? {
    let solids = solidElements(at: target.center, target: target)
    if solids.isEmpty { return "nothing visible (the app may be hidden by a system sheet)" }
    // A bar takes touches anywhere in its frame, not only on its buttons.
    let bar = bars(on: frame).first { $0.frame.contains(target.center) && !$0.holds(target) }
    guard let other = bar ?? solids.first(where: { !$0.isTarget })?.element else { return nil }
    return
      "\(other.elementType.wireType) id=\(other.identifier) label=\(other.label) \(Rect(other.frame))"
  }

  /// On the app's snapshot: the part of the screen between the bars at its top and bottom edges;
  /// `nil` when the element at `target` is in one of them (a tab's button).
  fileprivate func clearBand(for target: CGRect) -> CGRect? {
    let screen = frame
    let bars = bars(on: screen)
    guard !bars.contains(where: { $0.holds(target) }) else { return nil }
    let top = bars.map(\.frame).filter { $0.midY < screen.midY }.map(\.maxY).max() ?? screen.minY
    let bottom =
      bars.map(\.frame).filter { $0.midY >= screen.midY }.map(\.minY).min() ?? screen.maxY
    return CGRect(x: screen.minX, y: top, width: screen.width, height: max(0, bottom - top))
  }

  /// The elements that would take a touch at `point` (the centre of `target`), in tree order, and
  /// whether each is the target or inside it: the outermost element with the target's frame and
  /// everything under it. Leaves are solid, and so are controls (a tab's button takes a touch
  /// anywhere in its frame) unless they hold the target. Other containers are transparent wherever
  /// none of their children are (SwiftUI lays full-screen toolbar hosts over the app), and so are
  /// anonymous elements (`other`/`group` without identifier or label).
  fileprivate func solidElements(at point: CGPoint, target: CGRect, inTarget: Bool = false)
    -> [(element: any XCUIElementSnapshot, isTarget: Bool)]
  {
    guard frame.contains(point) else { return [] }
    let isTarget = inTarget || frame.isAlmostEqual(to: target)
    let inside = children.flatMap {
      $0.solidElements(at: point, target: target, inTarget: isTarget)
    }
    let solid =
      children.isEmpty || frame.isAlmostEqual(to: target)
      || (elementType.isControl && !inside.contains { $0.isTarget })
    guard solid else { return inside }
    switch elementType {
    case .application, .window: return inside
    case .other, .group:
      return identifier.isEmpty && label.isEmpty ? inside : [(self, isTarget)] + inside
    default: return [(self, isTarget)] + inside
    }
  }

  /// The navigation bars, tab bars and toolbars on `screen`, in tree order: those under a third of
  /// its height, as SwiftUI also hosts toolbars in full-screen elements.
  fileprivate func bars(on screen: CGRect) -> [any XCUIElementSnapshot] {
    let isBar =
      [.navigationBar, .tabBar, .toolbar].contains(elementType) && frame.height < screen.height / 3
    return (isBar ? [self] : []) + children.flatMap { $0.bars(on: screen) }
  }

  /// Whether the element at `target` is this one or under it.
  fileprivate func holds(_ target: CGRect) -> Bool {
    frame.isAlmostEqual(to: target) || children.contains { $0.holds(target) }
  }

  /// Leaves with a label or identifier, in tree order.
  fileprivate var namedLeaves: [any XCUIElementSnapshot] {
    guard children.isEmpty else { return children.flatMap(\.namedLeaves) }
    return label.isEmpty && identifier.isEmpty ? [] : [self]
  }
}

extension XCUIElement.ElementType {
  fileprivate var isControl: Bool {
    [.button, .tab, .link, .switch, .toggle].contains(self)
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
