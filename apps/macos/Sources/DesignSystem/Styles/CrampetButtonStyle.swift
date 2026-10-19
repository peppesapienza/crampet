import SwiftUI

/// Crampet's buttons: `.buttonStyle(.crampet(.primary))`. Height follows `controlSize`.
public struct CrampetButtonStyle: ButtonStyle {
  public enum Kind: Sendable, Hashable, CaseIterable {
    /// The near-white button: the one main action of a screen.
    case primary
    case secondary
    /// Toolbar and row actions, and Cancel.
    case ghost
    case destructive
    /// Starts or steers an agent (New flow, Author): the accent, as agent activity is.
    case agent
  }

  public let kind: Kind

  public init(_ kind: Kind) {
    self.kind = kind
  }

  public func makeBody(configuration: Configuration) -> some View {
    Styled(kind: kind, configuration: configuration)
  }

  // A view, not `makeBody` alone, so it can read the environment and track hover.
  private struct Styled: View {
    let kind: Kind
    let configuration: Configuration
    @Environment(\.controlSize) private var controlSize
    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovered = false

    var body: some View {
      let shape = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
      configuration.label
        .font(font)
        .labelStyle(Label())
        .lineLimit(1)
        .padding(.horizontal, padding)
        .frame(minHeight: height)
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
      case .primary, .agent: .canvas
      case .secondary: .ink
      case .ghost: isActive ? .ink : .inkMuted
      case .destructive: .fail
      }
    }

    private var fill: Color {
      switch kind {
      case .primary: configuration.isPressed ? .ink.opacity(0.85) : .ink
      case .agent: configuration.isPressed ? .glacier.opacity(0.85) : .glacier
      case .secondary: isActive ? .raised : .surface
      case .ghost: isActive ? .raised : .clear
      case .destructive: configuration.isPressed ? .fail.opacity(0.2) : .fail.wash
      }
    }

    private var border: Color {
      switch kind {
      case .secondary: .hairlineStrong
      case .destructive: .fail.opacity(0.3)
      case .primary, .ghost, .agent: .clear
      }
    }
  }

  // The system's label spacing is wider than the prototype's 6 pt between icon and title.
  private struct Label: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
      HStack(spacing: Space.xs + Space.xxs) {
        configuration.icon
        configuration.title
      }
    }
  }
}

extension ButtonStyle where Self == CrampetButtonStyle {
  public static func crampet(_ kind: CrampetButtonStyle.Kind) -> Self { CrampetButtonStyle(kind) }
}
