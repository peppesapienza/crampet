// Geometry shared by the driver wire format and the domain: plain values in points, encoded as
// `{"x":…,"y":…,"width":…,"height":…}` (CoreGraphics' own Codable form is nested arrays, and
// isn't what a Kotlin driver should have to mirror). Platform code converts to CoreGraphics at
// its edge.

/// Screen coordinates in points, origin top-left, in the current orientation.
public struct Point: Codable, Sendable, Hashable {
  public let x: Double
  public let y: Double

  public init(x: Double, y: Double) {
    self.x = x
    self.y = y
  }
}

public struct Size: Codable, Sendable, Hashable {
  public let width: Double
  public let height: Double

  public init(width: Double, height: Double) {
    self.width = width
    self.height = height
  }
}

public struct Rect: Codable, Sendable, Hashable, CustomStringConvertible {
  public let x: Double
  public let y: Double
  public let width: Double
  public let height: Double

  public init(x: Double, y: Double, width: Double, height: Double) {
    self.x = x
    self.y = y
    self.width = width
    self.height = height
  }

  /// A rectangle at the origin, e.g. the screen.
  public init(size: Size) {
    self.init(x: 0, y: 0, width: size.width, height: size.height)
  }

  public var maxX: Double { x + width }
  public var maxY: Double { y + height }
  public var center: Point { Point(x: x + width / 2, y: y + height / 2) }
  /// No area: zero or negative width or height.
  public var isEmpty: Bool { width <= 0 || height <= 0 }

  /// Whether the two overlap with a positive area (touching edges don't count).
  public func intersects(_ other: Rect) -> Bool {
    !isEmpty && !other.isEmpty && x < other.maxX && other.x < maxX && y < other.maxY
      && other.y < maxY
  }

  /// The area both cover, or `nil` when they don't overlap with a positive area.
  public func intersection(_ other: Rect) -> Rect? {
    guard intersects(other) else { return nil }
    let (minX, minY) = (max(x, other.x), max(y, other.y))
    return Rect(
      x: minX, y: minY, width: min(maxX, other.maxX) - minX, height: min(maxY, other.maxY) - minY)
  }

  /// `(152.7, 498.3, 96.7×20.3)`: origin and size, rounded to 0.1 pt.
  public var description: String {
    let (x, y, width, height) = (x.rounded1, y.rounded1, width.rounded1, height.rounded1)
    return "(\(x), \(y), \(width)×\(height))"
  }
}

extension Double {
  fileprivate var rounded1: Double { (self * 10).rounded() / 10 }
}
