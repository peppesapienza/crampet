import CoreGraphics

/// Spacing on Tailwind's 4 pt scale, which shadcn uses (`0.5`, `1`, `2`, `3`, `4`, `6`, `8`). Use a
/// step as it is: a value between steps rounds to the nearest one rather than adding two.
public enum Space {
  public static let xxs: CGFloat = 2
  public static let xs: CGFloat = 4
  public static let sm: CGFloat = 8
  public static let md: CGFloat = 12
  public static let lg: CGFloat = 16
  public static let xl: CGFloat = 24
  public static let xxl: CGFloat = 32
}
