import SwiftUI

/// A selector's robustness, A (best) to F. Mirrors the domain's `ElementSelector.Grade`, which
/// DesignSystem can't import (ADR-0014); Features maps one to the other.
public enum SelectorGrade: String, Sendable, Hashable, CaseIterable {
  case a = "A"
  case b = "B"
  case c = "C"
  case d = "D"
  /// By screen coordinates: the worst, so it's the one grade drawn solid.
  case f = "F"

  var tone: StatusTone {
    switch self {
    case .a: .pass
    case .b: .agent
    case .c: .attention
    case .d, .f: .fail
    }
  }
}

/// A selector's grade as a letter in a tinted square: `SelectorGradeBadge(.b)`.
public struct SelectorGradeBadge: View {
  private let grade: SelectorGrade

  private static let side: CGFloat = 20

  public init(_ grade: SelectorGrade) {
    self.grade = grade
  }

  public var body: some View {
    let color = grade.tone.color
    Text(grade.rawValue)
      .font(.caption.monospaced().weight(.semibold))
      .foregroundStyle(grade == .f ? .canvas : color)
      .frame(width: Self.side, height: Self.side)
      .background(
        grade == .f ? color : color.wash,
        in: RoundedRectangle(cornerRadius: Radius.badge, style: .continuous)
      )
      .accessibilityElement()
      .accessibilityLabel(Text("Selector grade \(grade.rawValue)"))
  }
}
