import Foundation

/// How fast frames arrive, over the last few seconds of their capture times, for the mirror's
/// tooltip.
struct FrameRate: Sendable, Hashable {
  /// Long enough to smooth the driver's jitter, short enough to show a stall.
  static let window: TimeInterval = 2

  private var captures: [Date] = []

  /// Frames a second, once two frames fall in the window.
  var perSecond: Double? {
    guard let first = captures.first, let last = captures.last, captures.count > 1,
      last > first
    else { return nil }
    return Double(captures.count - 1) / last.timeIntervalSince(first)
  }

  mutating func record(_ capturedAt: Date) {
    captures.append(capturedAt)
    captures.removeAll { capturedAt.timeIntervalSince($0) > Self.window }
  }
}
