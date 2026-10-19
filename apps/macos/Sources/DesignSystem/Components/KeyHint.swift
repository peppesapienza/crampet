import SwiftUI

/// A keyboard shortcut as a key cap: `KeyHint("⌘R")`, or `KeyHint(shortcut)` from the same
/// `KeyboardShortcut` a command uses, so the hint can't drift from the menu.
public struct KeyHint: View {
  private let keys: String

  public init(_ keys: String) {
    self.keys = keys
  }

  public init(_ shortcut: KeyboardShortcut) {
    self.keys = shortcut.symbols
  }

  public var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.badge, style: .continuous)
    Text(keys)
      .font(.caption)
      .monospacedDigit()
      // Hierarchical styles, so a cap inside a primary button takes the button's ink.
      .foregroundStyle(.secondary)
      .padding(.horizontal, Space.xs + Space.xxs / 2)
      .background(.quinary, in: shape)
      .overlay { shape.strokeBorder(.quaternary, lineWidth: Stroke.hairline) }
      .overlay(alignment: .bottom) {
        // A second hairline makes the bottom edge thicker, as a key cap's is.
        Rectangle().fill(.quaternary).frame(height: Stroke.hairline)
          .padding(.horizontal, Radius.badge / 2)
          .padding(.bottom, Stroke.hairline)
      }
      .accessibilityLabel(Text(keys))
  }
}

extension KeyboardShortcut {
  /// Modifiers in the order macOS menus draw them: ⌃ ⌥ ⇧ ⌘.
  fileprivate var symbols: String {
    let modifierSymbols: [(EventModifiers, String)] = [
      (.control, "⌃"), (.option, "⌥"), (.shift, "⇧"), (.command, "⌘"),
    ]
    let prefix = modifierSymbols.filter { modifiers.contains($0.0) }.map(\.1).joined()
    return prefix + key.symbol
  }
}

extension KeyEquivalent {
  fileprivate var symbol: String {
    switch self {
    case .return: "↩"
    case .escape: "⎋"
    case .delete: "⌫"
    case .deleteForward: "⌦"
    case .tab: "⇥"
    case .space: "Space"
    case .upArrow: "↑"
    case .downArrow: "↓"
    case .leftArrow: "←"
    case .rightArrow: "→"
    case .home: "↖"
    case .end: "↘"
    case .pageUp: "⇞"
    case .pageDown: "⇟"
    default: String(character).uppercased()
    }
  }
}
