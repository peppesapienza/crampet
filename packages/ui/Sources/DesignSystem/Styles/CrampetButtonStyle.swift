import SwiftUI

/// Crampet's buttons: `.buttonStyle(.crampet(.primary))`. Height follows `controlSize`.
public struct CrampetButtonStyle: ButtonStyle {
  public enum Kind: Sendable, Hashable, CaseIterable {
    /// The one main action of a screen: ink on light, accent-lit dark on dark.
    case primary
    case secondary
    /// Toolbar and row actions, and Cancel.
    case ghost
    case destructive
    /// Starts or steers an agent (New flow, Author): the accent, as agent activity is.
    case agent
  }

  public let kind: Kind
  /// A square button showing only the label's icon, as the toolbar's inspector toggle.
  public let isIconOnly: Bool

  public init(_ kind: Kind, iconOnly: Bool = false) {
    self.kind = kind
    self.isIconOnly = iconOnly
  }

  public func makeBody(configuration: Configuration) -> some View {
    Styled(kind: kind, isIconOnly: isIconOnly, configuration: configuration)
  }

  // A view, not `makeBody` alone, so it can read the environment and track hover.
  private struct Styled: View {
    let kind: Kind
    let isIconOnly: Bool
    let configuration: Configuration
    @Environment(\.controlSize) private var controlSize
    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovered = false

    var body: some View {
      let shape = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
      configuration.label
        .font(font)
        .labelStyle(Label(isIconOnly: isIconOnly))
        .lineLimit(1)
        .padding(.horizontal, isIconOnly ? 0 : padding)
        .frame(minWidth: isIconOnly ? height : nil, minHeight: height)
        .foregroundStyle(foreground)
        .background(fill, in: shape)
        .overlay { shape.strokeBorder(border, lineWidth: Stroke.hairline) }
        .contentShape(shape)
        .opacity(isEnabled ? 1 : 0.4)
        .onHover { isHovered = $0 }
    }

    private var isActive: Bool { configuration.isPressed || (isHovered && isEnabled) }

    private var height: CGFloat {
      switch controlSize {
      case .mini: 20
      case .small: 24
      case .large, .extraLarge: 32
      default: 28
      }
    }

    private var padding: CGFloat {
      switch controlSize {
      case .mini, .small: Space.sm
      default: Space.md
      }
    }

    private var font: Font {
      switch controlSize {
      case .mini, .small: .caption.weight(.medium)
      default: .callout.weight(.medium)
      }
    }

    private var foreground: Color {
      switch kind {
      case .primary: .primaryActionInk
      case .agent: .canvas
      case .secondary: .ink
      case .ghost: isActive ? .ink : .inkMuted
      case .destructive: .fail
      }
    }

    private var fill: Color {
      switch kind {
      case .primary: configuration.isPressed ? .primaryAction.opacity(0.85) : .primaryAction
      case .agent: configuration.isPressed ? .glacier.opacity(0.85) : .glacier
      case .secondary: isActive ? .raised : .surface
      case .ghost: isActive ? .raised : .clear
      case .destructive: configuration.isPressed ? .fail.opacity(0.2) : .fail.wash
      }
    }

    private var border: Color {
      switch kind {
      case .primary: .primaryActionInk.opacity(0.3)
      case .secondary: .hairlineStrong
      case .destructive: .fail.opacity(0.3)
      case .ghost, .agent: .clear
      }
    }
  }

  // The system's label spacing is wider than the prototype's 6 pt between icon and title.
  private struct Label: LabelStyle {
    let isIconOnly: Bool

    func makeBody(configuration: Configuration) -> some View {
      if isIconOnly {
        // The system's style, which keeps the title as the accessibility label.
        SwiftUI.Label(configuration).labelStyle(.iconOnly)
      } else {
        HStack(spacing: Space.sm) {
          configuration.icon
          configuration.title
        }
      }
    }
  }
}

extension ButtonStyle where Self == CrampetButtonStyle {
  public static func crampet(_ kind: CrampetButtonStyle.Kind, iconOnly: Bool = false) -> Self {
    CrampetButtonStyle(kind, iconOnly: iconOnly)
  }
}
