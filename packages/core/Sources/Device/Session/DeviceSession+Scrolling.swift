import CrampetPrimitives

extension Snapshot {
  /// Where to scroll when no container is named: the largest scroll view of the app on screen,
  /// preferring one that runs the way of `direction` (taller than wide for up and down), else the
  /// screen.
  func scrollArea(_ direction: DeviceSession.ScrollDirection) -> Rect {
    let screen = Rect(size: self.screen)
    let visible = root.preOrder.filter { $0.traits.contains(.scrollable) }
      .compactMap { $0.frame.intersection(screen) }
    let vertical = direction == .up || direction == .down
    let along = visible.filter { ($0.height >= $0.width) == vertical }
    return (along.isEmpty ? visible : along).max { $0.width * $0.height < $1.width * $1.height }
      ?? screen
  }
}

extension Snapshot {
  /// The navigation bar's back button, which iOS gives the identifier `BackButton`. Other buttons of
  /// the bar (Cancel, Done) don't go back, so they never stand in for it.
  var backButton: ElementNode? {
    root.preOrder.filter { $0.role == .navigationBar }
      .lazy.compactMap { $0.preOrder.first { $0.role == .button && $0.identifier == "BackButton" } }
      .first
  }
}

extension Rect {
  /// A drag through the middle of the area, from 70% to 30% of the way across it, that brings in
  /// content `direction` of what's shown: content below comes in on a drag upwards. Keeping clear
  /// of the area's edges keeps clear of the screen's, whose swipes are the system's.
  func swipe(_ direction: DeviceSession.ScrollDirection) -> (start: Point, end: Point) {
    let (near, far) = (0.3, 0.7)
    return switch direction {
    case .down:
      (Point(x: center.x, y: y + height * far), Point(x: center.x, y: y + height * near))
    case .up:
      (Point(x: center.x, y: y + height * near), Point(x: center.x, y: y + height * far))
    case .right:
      (Point(x: x + width * far, y: center.y), Point(x: x + width * near, y: center.y))
    case .left:
      (Point(x: x + width * near, y: center.y), Point(x: x + width * far, y: center.y))
    }
  }
}
