import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// The authoring session beside its thread: the flow it saves, and each agent's model and spend.
struct AuthoringInspectorSection: View {
  let state: AuthoringViewState

  var body: some View {
    InspectorSection("Session") {
      if let flowID = state.flowID {
        LabeledContent("Flow") { CopyableValue(flowID.rawValue) }
      }
      LabeledContent("Environment") { Text(state.environment ?? "None") }
      ForEach(state.agents, id: \.role) { agent in
        LabeledContent(agent.role.roleTitle) {
          VStack(alignment: .trailing, spacing: Space.xxs) {
            Text(agent.model).font(.code)
            Text(
              """
              \(agent.turns) \(agent.turns == 1 ? "turn" : "turns") · \
              \(agent.costUSD.dollars)
              """
            )
            .foregroundStyle(.inkSubtle)
            .monospacedDigit()
          }
        }
      }
      if state.costUSD > 0 {
        LabeledContent("Spent") {
          Text(state.costUSD.dollars).monospacedDigit()
        }
      }
    }
  }
}
