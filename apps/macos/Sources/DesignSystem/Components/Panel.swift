import SwiftUI

/// A flat content panel: surface on canvas, a hairline instead of a shadow (D56).
public struct Panel<Content: View>: View {
  private let content: Content

  public init(@ViewBuilder content: () -> Content) {
    self.content = content()
  }

  public var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    content
      .padding(Space.lg)
      .frame(maxWidth: .infinity, alignment: .leading)
      .background(.surface, in: shape)
      .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
  }
}
