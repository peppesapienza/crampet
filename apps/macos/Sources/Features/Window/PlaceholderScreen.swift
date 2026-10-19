import CrampetWorkspace
import SwiftUI

/// A place whose screen isn't built yet.
struct PlaceholderScreen: View {
  let route: Route
  let message: LocalizedStringKey

  var body: some View {
    ContentUnavailableView(route.title, systemImage: route.systemImage, description: Text(message))
  }
}
