import CrampetPrimitives

extension ActPayload {
  public enum Target: Codable, Sendable, Hashable {
    case element(query: ElementQuery, expectedFrame: Rect?)
    case point(x: Double, y: Double)
  }
}

extension ActPayload {
  public enum Action: Codable, Sendable, Hashable {
    case tap
    case doubleTap
    case longPress(durationMs: Int)
    /// `replace: true` clears the field first and verifies it is empty before typing.
    case typeText(text: String, replace: Bool)
    case clear
    case scrollIntoView
  }
}

public struct ActPayload: Codable, Sendable, Hashable {
  public let appId: String
  public let target: Target
  public let action: Action
  public let timeoutMs: Int
  /// Points the resolved centre may drift from `expectedFrame` before `TARGET_MOVED`.
  public let maxFrameDrift: Double
  /// Tap the centre of the frame re-resolved in this request when the element API can't act.
  public let allowCoordinateFallback: Bool

  public init(
    appId: String,
    target: Target,
    action: Action,
    timeoutMs: Int = 3000,
    maxFrameDrift: Double = 24,
    allowCoordinateFallback: Bool = true
  ) {
    self.appId = appId
    self.target = target
    self.action = action
    self.timeoutMs = timeoutMs
    self.maxFrameDrift = maxFrameDrift
    self.allowCoordinateFallback = allowCoordinateFallback
  }
}

public struct ActResult: Codable, Sendable, Hashable {
  public enum Method: String, Codable, Sendable {
    case element
    case coordinateAtResolvedFrame
    case point
  }

  public let method: Method
  public let resolvedFrame: Rect?
  public let matches: Int
  public let durationMs: Int

  public init(method: Method, resolvedFrame: Rect?, matches: Int, durationMs: Int) {
    self.method = method
    self.resolvedFrame = resolvedFrame
    self.matches = matches
    self.durationMs = durationMs
  }
}

public struct SwipePayload: Codable, Sendable, Hashable {
  public let from: Point
  public let to: Point
  public let durationMs: Int

  public init(from: Point, to: Point, durationMs: Int = 300) {
    self.from = from
    self.to = to
    self.durationMs = durationMs
  }
}
