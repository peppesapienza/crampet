import CrampetWorkspace
import SwiftUI

#if DEBUG
  // A scripted session on the fixture's welcome screen (`authored-flow`), stopped at each state
  // that waits for the person, at work, and at its end (D67).

  @MainActor private func session(through phase: AuthoringViewState.Phase?) -> some View {
    AuthoringSessionView(
      authoring: .preview("authored-flow", through: phase), showFlow: {}, runFlow: { _ in },
      startAnother: { _ in }
    )
    .frame(width: 820, height: 900)
  }

  #Preview("Planning") { session(through: .planning) }
  #Preview("Plan review") { session(through: .awaitingPlanReview) }
  #Preview("Exploring") { session(through: .exploring) }
  #Preview("Question") { session(through: .needsInput) }
  #Preview("Walk review") { session(through: .awaitingReview) }
  #Preview("Save") { session(through: .awaitingSave) }
  #Preview("Saved, dark") { session(through: nil).preferredColorScheme(.dark) }
  #Preview("Saved, light") { session(through: nil).preferredColorScheme(.light) }
#endif
