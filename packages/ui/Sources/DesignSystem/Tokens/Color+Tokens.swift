import SwiftUI

// Each token is an asset-catalog color with a designed dark and light value (D57), in
// Colors.xcassets. As `ShapeStyle` members, call sites read like the system's own styles:
// `.background(.surface)`, `.foregroundStyle(.inkMuted)`.
extension ShapeStyle where Self == Color {
  public static var canvas: Color { Color("canvas", bundle: .module) }
  /// The sidebar, the inspector and side panels: the system's chrome painted flat (D56).
  public static var sidebar: Color { Color("sidebar", bundle: .module) }
  public static var surface: Color { Color("surface", bundle: .module) }
  /// Selected rows, inputs, and hovered or pressed controls.
  public static var raised: Color { Color("raised", bundle: .module) }
  /// Borders do the work shadows would: only floating layers get a shadow.
  public static var hairline: Color { Color("hairline", bundle: .module) }
  public static var hairlineStrong: Color { Color("hairlineStrong", bundle: .module) }
  public static var ink: Color { Color("ink", bundle: .module) }
  public static var inkMuted: Color { Color("inkMuted", bundle: .module) }
  public static var inkSubtle: Color { Color("inkSubtle", bundle: .module) }
  /// The one accent: focus, links and agent activity, never status.
  public static var glacier: Color { Color("glacier", bundle: .module) }
  /// Accents beside glacier that only tell agents apart (an agent's badge), never status.
  public static var iris: Color { Color("iris", bundle: .module) }
  public static var ember: Color { Color("ember", bundle: .module) }
  /// The primary button: ink on light, a dark fill lit by the accent on dark, so the one main
  /// action stands out without a white block in the dark chrome.
  public static var primaryAction: Color { Color("primaryAction", bundle: .module) }
  public static var primaryActionInk: Color { Color("primaryActionInk", bundle: .module) }
  public static var pass: Color { Color("pass", bundle: .module) }
  /// Failed, and destructive actions.
  public static var fail: Color { Color("fail", bundle: .module) }
  public static var running: Color { Color("running", bundle: .module) }
  /// Needs input: an agent's question, a proposal waiting for review.
  public static var attention: Color { Color("attention", bundle: .module) }
  /// YAML in the editor and code views, as the prototype colours it: keys, quoted strings, and
  /// plain values (numbers, booleans, null).
  public static var syntaxKey: Color { Color("syntaxKey", bundle: .module) }
  public static var syntaxString: Color { Color("syntaxString", bundle: .module) }
  public static var syntaxValue: Color { Color("syntaxValue", bundle: .module) }
}

extension Color {
  /// A tint behind text of this color (badges, a failed step's row), so status reads without a
  /// second, hand-picked color per token.
  public var wash: Color { opacity(0.12) }
}
