import SwiftUI

/// A project window asked for without a checkout, as the tab bar's + and Window ▸ New Tab do: a
/// project is chosen in Welcome, so it opens Welcome and closes itself.
public struct NoCheckoutWindow: View {
  @Environment(\.openWindow) private var openWindow
  @Environment(\.dismiss) private var dismiss

  public init() {}

  public var body: some View {
    Color.clear
      .onAppear {
        openWindow(id: WelcomeView.windowID)
        dismiss()
      }
  }
}
