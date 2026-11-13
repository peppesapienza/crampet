import CrampetDesignSystem
import SwiftUI

extension View {
  /// A light that sweeps across the view while `isActive`, for work in progress (shadcn's
  /// Shimmer). It stays still under Reduce Motion: the words say it's running too.
  public func shimmering(_ isActive: Bool = true) -> some View {
    modifier(Shimmer(isActive: isActive))
  }
}

private struct Shimmer: ViewModifier {
  let isActive: Bool
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  private static let period: TimeInterval = 1.6

  func body(content: Content) -> some View {
    if isActive && !reduceMotion {
      content.overlay {
        TimelineView(.animation) { context in
          let progress =
            context.date.timeIntervalSinceReferenceDate.truncatingRemainder(
              dividingBy: Self.period) / Self.period
          GeometryReader { geometry in
            let width = geometry.size.width
            let band = max(width * 0.4, 32)
            LinearGradient(
              colors: [.clear, Color.canvas.opacity(0.75), .clear], startPoint: .leading,
              endPoint: .trailing
            )
            .frame(width: band)
            .offset(x: -band + progress * (width + band))
          }
        }
        .mask { content }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
      }
    } else {
      content
    }
  }
}
