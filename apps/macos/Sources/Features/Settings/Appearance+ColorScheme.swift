import AppKit
import CrampetWorkspace
import SwiftUI

extension Appearance {
  /// `nil` follows the system.
  var nsAppearance: NSAppearance? {
    switch self {
    case .system: nil
    case .light: NSAppearance(named: .aqua)
    case .dark: NSAppearance(named: .darkAqua)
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

  // The app's appearance, not `.preferredColorScheme`: that one doesn't put back a window it
  // forced dark or light when it's set to `nil`, so System would leave open windows as they were.
  func body(content: Content) -> some View {
    content.onChange(of: appearance, initial: true) { _, appearance in
      NSApp.appearance = appearance.nsAppearance
    }
  }
}
