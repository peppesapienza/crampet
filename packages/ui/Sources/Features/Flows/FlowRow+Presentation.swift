import CrampetDesignSystem
import CrampetFlows
import SwiftUI

// DesignSystem never sees the domain (ADR-0014): grades and results map to its badges here.

extension ElementSelector.Grade {
  /// What a selector of this grade finds an element by (docs/04-flow-format.md, Selectors).
  var basis: LocalizedStringKey {
    switch self {
    case .a: "identifier"
    case .b: "role + label"
    case .c: "text only"
    case .d: "position"
    case .f: "coordinates"
    }
  }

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
