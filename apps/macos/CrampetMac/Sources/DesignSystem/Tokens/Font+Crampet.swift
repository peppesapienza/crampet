import SwiftUI

// Text uses the system's `Font.TextStyle`s as they are (body 13, callout 12, caption 11,
// headline 13 semibold, title2 17, largeTitle 26 on macOS), so Dynamic Type and the chrome's
// typeface apply everywhere (D58). Code is the same styles `.monospaced()`.
extension Font {
  /// Ids, selectors, YAML and logs.
  public static var code: Font { .callout.monospaced() }
}
