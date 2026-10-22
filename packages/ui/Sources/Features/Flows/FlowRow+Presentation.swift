import CrampetDesignSystem
import CrampetFlows

// DesignSystem never sees the domain (ADR-0014): grades and results map to its badges here.

extension ElementSelector.Grade {
  var badge: SelectorGrade {
    switch self {
    case .a: .a
    case .b: .b
    case .c: .c
    case .d: .d
    case .f: .f
    }
  }
}
