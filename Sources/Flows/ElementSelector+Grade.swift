extension ElementSelector {
  /// How robust a selector is, A (best) to F. Computed, never stored: it feeds the UI badge and
  /// the phase-2 selector-debt report (docs/04-flow-format.md, Selectors).
  public enum Grade: String, Comparable, Sendable, CaseIterable {
    /// By identifier.
    case a = "A"
    /// By role and label (or text): breaks on copy changes and localisation.
    case b = "B"
    /// By label, text or value alone.
    case c = "C"
    /// By position: an index, or only a role and relations.
    case d = "D"
    /// By screen coordinates.
    case f = "F"

    /// Raw values sort by grade: "A" < "B" < … < "F".
    public static func < (lhs: Self, rhs: Self) -> Bool { lhs.rawValue < rhs.rawValue }

    /// One grade worse: D becomes F, F stays F.
    var lowered: Self {
      switch self {
      case .a: .b
      case .b: .c
      case .c: .d
      case .d, .f: .f
      }
    }
  }

  /// Relations don't change the grade; an `index` makes it at best D; `contains`/`matches` lower
  /// it by one (D16).
  public var grade: Grade {
    if point != nil { return .f }
    var grade: Grade =
      if identifier != nil {
        .a
      } else if role != nil && (label != nil || text != nil) {
        .b
      } else if label != nil || text != nil || value != nil {
        .c
      } else {
        .d
      }
    if index != nil { grade = max(grade, .d) }
    if textMatches.contains(where: \.isLoose) { grade = grade.lowered }
    return grade
  }
}
