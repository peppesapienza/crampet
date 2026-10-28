import SwiftUI

/// A divider between a table's or panel's rows.
public struct HairlineDivider: View {
  public init() {}

  public var body: some View {
    Rectangle().fill(.hairline).frame(height: Stroke.hairline)
  }
}

extension View {
  /// Rows on a flat surface with a hairline border and rounded corners, as the prototype's tables
  /// (D56).
  public func tableSurface() -> some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    return background(.surface, in: shape)
      .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
      .clipShape(shape)
  }
}
