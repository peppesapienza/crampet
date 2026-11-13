import SwiftUI

struct HomeView: View {
  @State private var showDetails = false
  @State private var picked = "nothing picked"

  var body: some View {
    NavigationStack {
      VStack(spacing: 24) {
        Text("Welcome back")
          .font(.title)
          .accessibilityIdentifier("home.greeting")
        // Deliberately no accessibilityIdentifier.
        Button("Show details") {
          showDetails = true
        }
        // Two identical buttons, to tap one by index among identical matches.
        Text(picked)
          .accessibilityIdentifier("home.picked")
        Button("Pick") { picked = "first" }
        Button("Pick") { picked = "second" }
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .accessibilityElement(children: .contain)
      .accessibilityIdentifier("tab.home")
      .navigationTitle("Home")
      .sheet(isPresented: $showDetails) {
        DetailsView()
      }
    }
  }
}
