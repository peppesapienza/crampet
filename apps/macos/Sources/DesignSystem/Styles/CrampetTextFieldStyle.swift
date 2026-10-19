import SwiftUI

/// Crampet's text field: `.textFieldStyle(.crampet)`. Focus shows as a glacier ring, the accent's
/// job (docs/09-macos-app.md).
public struct CrampetTextFieldStyle: TextFieldStyle {
  /// A step taller than a regular button (28), as the prototype's fields are.
  private static let height: CGFloat = 30

  public init() {}

  // `_body` is the protocol's only requirement; SwiftUI hands it the field without a bezel.
  public func _body(configuration: TextField<Self._Label>) -> some View {
    configuration.modifier(Chrome())
  }

  // A modifier, so the field can track its own focus. `_body` isn't main-actor isolated, so the
  // modifier is made there by a nonisolated init and holds nothing but its own state.
  private struct Chrome: ViewModifier {
    @FocusState private var isFocused: Bool
    @Environment(\.isEnabled) private var isEnabled

    nonisolated init() {}

    func body(content: Content) -> some View {
      let shape = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
      content
        // Without it the field keeps the system's inner bezel inside this one.
        .textFieldStyle(.plain)
        .font(.body)
        .foregroundStyle(.ink)
        .focused($isFocused)
        .focusEffectDisabled()
        .padding(.horizontal, Space.sm + Space.xxs)
        .frame(minHeight: CrampetTextFieldStyle.height)
        .background(.canvas, in: shape)
        .overlay {
          shape.strokeBorder(isFocused ? .glacier : .hairlineStrong, lineWidth: Stroke.hairline)
        }
        .background {
          if isFocused {
            shape.stroke(Color.glacier.wash, lineWidth: Stroke.focusRing * 2)
          }
        }
        .opacity(isEnabled ? 1 : 0.4)
    }
  }
}

extension TextFieldStyle where Self == CrampetTextFieldStyle {
  public static var crampet: Self { CrampetTextFieldStyle() }
}
