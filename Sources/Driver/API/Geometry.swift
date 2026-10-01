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

  public var center: Point { Point(x: x + width / 2, y: y + height / 2) }

  /// `(152.7, 498.3, 96.7×20.3)`: origin and size, rounded to 0.1 pt.
  public var description: String {
    let (x, y, width, height) = (x.rounded1, y.rounded1, width.rounded1, height.rounded1)
    return "(\(x), \(y), \(width)×\(height))"
  }
}

extension Double {
  fileprivate var rounded1: Double { (self * 10).rounded() / 10 }
}
