import CrampetDesignSystem
import SwiftUI

/// The one place a person replies to an agent session (shadcn's Prompt Input): words, a hint on
/// the leading side and the actions the session takes now on the trailing one. While an agent
/// works the field is closed and its prompt says what it's doing. Return sends what `.onSubmit` on
/// the composer says.
public struct FeedComposer<Accessory: View, Actions: View>: View {
  @Binding private var text: String
  private let prompt: Text
  private let isEditable: Bool
  private let accessory: Accessory
  private let actions: Actions
  @FocusState private var isFocused: Bool

  public init(
    text: Binding<String>, prompt: Text, isEditable: Bool = true,
    @ViewBuilder accessory: () -> Accessory,
    @ViewBuilder actions: () -> Actions
  ) {
    self._text = text
    self.prompt = prompt
    self.isEditable = isEditable
    self.accessory = accessory()
    self.actions = actions()
  }

  public var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.sheet, style: .continuous)
    VStack(alignment: .leading, spacing: Space.sm) {
      if isEditable {
        TextField(text: $text, prompt: prompt, axis: .vertical) { prompt }
          .textFieldStyle(.plain)
          .font(.body)
          .foregroundStyle(.ink)
          .lineLimit(1...6)
          .focused($isFocused)
      } else {
        prompt.font(.body).foregroundStyle(.inkSubtle).lineLimit(1)
      }
      HStack(spacing: Space.sm) {
        accessory
          .font(.callout)
          .foregroundStyle(.inkSubtle)
          .lineLimit(1)
        Spacer(minLength: Space.sm)
        actions
      }
      .controlSize(.small)
    }
    .padding(.horizontal, Space.md)
    .padding(.vertical, Space.sm)
    .background(.surface, in: shape)
    .overlay {
      // The text field style's focus, so every field in the app focuses alike.
      shape.strokeBorder(isFocused ? .glacier : .hairlineStrong, lineWidth: Stroke.hairline)
    }
    .background {
      if isFocused { shape.stroke(Color.glacier.wash, lineWidth: Stroke.focusRing * 2) }
    }
    .onAppear { if isEditable { isFocused = true } }
    .onChange(of: isEditable) { if isEditable { isFocused = true } }
  }
}

extension FeedComposer where Accessory == EmptyView {
  public init(
    text: Binding<String>, prompt: Text, isEditable: Bool = true,
    @ViewBuilder actions: () -> Actions
  ) {
    self.init(
      text: text, prompt: prompt, isEditable: isEditable,
      accessory: { EmptyView() }, actions: actions)
  }
}

/// Stops the agent at work, as chat apps' round stop button.
public struct StopButton: View {
  private let action: () -> Void

  private static let size: CGFloat = 24

  public init(action: @escaping () -> Void) {
    self.action = action
  }

  public var body: some View {
    Button(action: action) {
      Image(systemName: "stop.fill")
        .font(.system(size: 9, weight: .bold))
        .foregroundStyle(.canvas)
        .frame(width: Self.size, height: Self.size)
        .background(.ink, in: .circle)
        .contentShape(.circle)
    }
    .buttonStyle(.plain)
    .accessibilityLabel(Text("Stop"))
  }
}
