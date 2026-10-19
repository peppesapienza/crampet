import CrampetWorkspace
import SwiftUI

struct OverviewView: View {
  let checkout: CheckoutReference

  var body: some View {
    ContentUnavailableView {
      Label(checkout.name, systemImage: Route.overview.systemImage)
    } description: {
      Text("Flows, recent pass rate and what needs your attention.")
    }
  }
}
