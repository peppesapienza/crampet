import AppKit
import CrampetDesignSystem
import SwiftUI

/// A long value on one line, as a form row's trailing text: truncated where it's least useful,
/// in full on hover, copied on click, with a moment's "Copied" to say so.
struct CopyableValue: View {
  private let value: String
  private let shown: String
  private let truncation: Text.TruncationMode
  private let alignment: Alignment
  @State private var copies = 0
  @State private var isCopied = false

  /// - Parameter shown: what the row shows, when shorter than what it copies (`~/…`).
  /// - Parameter alignment: `.trailing` for a value in a row; `.leading` for one on its own line.
  init(
    _ value: String, shown: String? = nil, truncation: Text.TruncationMode = .middle,
    alignment: Alignment = .trailing
  ) {
    self.value = value
    self.shown = shown ?? value
    self.truncation = truncation
    self.alignment = alignment
  }

  var body: some View {
    Button {
      NSPasteboard.general.clearContents()
      NSPasteboard.general.setString(value, forType: .string)
      copies += 1
    } label: {
      Group {
        if isCopied {
          Label("Copied", systemImage: "checkmark").foregroundStyle(.pass)
        } else {
          Text(shown).truncationMode(truncation)
        }
      }
      .lineLimit(1)
      .frame(maxWidth: .infinity, alignment: alignment)
      .contentShape(.rect)
    }
    .buttonStyle(.plain)
    .help(value)
    .accessibilityHint("Copies it")
    .task(id: copies) {
      guard copies > 0 else { return }
      isCopied = true
      try? await Task.sleep(for: .seconds(1.2))
      isCopied = false
    }
  }
}
