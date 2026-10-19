import CoreGraphics

/// Corner radii, growing with the element; pills use `Capsule` rather than a large radius.
public enum Radius {
  /// Badges, key caps, tags.
  public static let badge: CGFloat = 4
  /// Buttons and fields.
  public static let control: CGFloat = 6
  /// Groups of controls: a segmented tab bar, a toolbar cluster.
  public static let group: CGFloat = 8
  public static let panel: CGFloat = 10
  public static let sheet: CGFloat = 12
}

/// Line widths. Borders are 1 pt hairlines in place of shadows (docs/09-macos-app.md).
public enum Stroke {
  public static let hairline: CGFloat = 1
  /// A focused field's ring, outside its border.
  public static let focusRing: CGFloat = 3
}
