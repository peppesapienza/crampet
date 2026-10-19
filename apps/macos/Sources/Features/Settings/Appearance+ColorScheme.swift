import CrampetWorkspace
import SwiftUI

extension Appearance {
  var colorScheme: ColorScheme? {
    switch self {
    case .system: nil
    case .light: .light
    case .dark: .dark
    }
  }

  var title: LocalizedStringKey {
    switch self {
    case .system: "System"
    case .light: "Light"
    case .dark: "Dark"
    }
  }
}

extension View {
  /// Applies the appearance setting (D57); every scene's root view calls it.
  public func crampetAppearance() -> some View {
    modifier(AppearanceModifier())
  }
}

private struct AppearanceModifier: ViewModifier {
  @AppStorage(Appearance.storageKey) private var appearance = Appearance.standard

  func body(content: Content) -> some View {
    content.preferredColorScheme(appearance.colorScheme)
  }
}
