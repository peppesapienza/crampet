import SwiftUI

/// A status as a dot, for sidebar sessions and table rows. It's decorative: the row next to it
/// says the status in words, so VoiceOver skips it.
public struct StatusDot: View {
  private let tone: StatusTone
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var isPulsing = false

  private static let diameter: CGFloat = 8
  /// How far the pulse grows, as the prototype's 6 pt ring around an 8 pt dot.
  private static let pulseScale: CGFloat = 2.5

  public init(_ tone: StatusTone) {
    self.tone = tone
  }

  public var body: some View {
    Circle()
      .fill(tone.color)
      .frame(width: Self.diameter, height: Self.diameter)
      .background {
        if tone.pulses && !reduceMotion {
          Circle()
            .fill(tone.color)
            .scaleEffect(isPulsing ? Self.pulseScale : 1)
            .opacity(isPulsing ? 0 : 0.55)
            .onAppear {
              withAnimation(.easeOut(duration: 1.6).repeatForever(autoreverses: false)) {
                isPulsing = true
              }
            }
            // So the pulse starts again when the tone comes back to one that pulses.
            .onDisappear { isPulsing = false }
        }
      }
      .accessibilityHidden(true)
  }
}
