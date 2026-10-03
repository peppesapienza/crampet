/// What an element is for, the same on every platform. Adapters map their native types onto it
/// (docs/05-device-layer.md §4); matching and the agent view use it. Several native types share a
/// role, so a role is never sent back to a driver: queries echo `ElementNode.nativeType` (D2).
///
/// A native type gets its own role only when it *behaves* differently (a menu button opens a
/// menu); where it sits is left to the tree (a toolbar button is a `button` inside a `toolbar`).
public enum Role: String, Codable, Sendable, Hashable, CaseIterable {
  // Controls
  case button
  /// Opens a menu or pop-up list.
  case menuButton
  /// Expands or collapses what follows it.
  case disclosure
  case link
  case tab
  case `switch`
  case checkbox
  /// One choice in a group.
  case radio
  case slider
  case stepper
  case picker
  case segmentedControl
  // Text
  case textField
  case secureTextField
  case searchField
  case textView
  case staticText
  case image
  // Collections and scrolling
  case list
  case cell
  case scrollView
  case scrollBar
  case webView
  // Bars and surfaces
  case navigationBar
  case tabBar
  case toolbar
  case alert
  case sheet
  case keyboard
  // Status
  case indicator
  // Structure
  case container
  case window
  case application
  case unknown
}
