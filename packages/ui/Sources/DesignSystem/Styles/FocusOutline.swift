import SwiftUI

extension View {
  /// A field's outline: a hairline at rest, the glacier border and its wash ring once focused.
  /// Every field in the app draws its focus through this.
  public func focusOutline(_ shape: some InsettableShape, isFocused: Bool) -> some View {
    overlay {
      shape.strokeBorder(isFocused ? .glacier : .hairlineStrong, lineWidth: Stroke.hairline)
    }
    .background {
      if isFocused { shape.stroke(Color.glacier.wash, lineWidth: Stroke.focusRing * 2) }
    }
  }
}
