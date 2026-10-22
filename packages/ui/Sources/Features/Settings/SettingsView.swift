import CrampetWorkspace
import SwiftUI

/// The `Settings` scene: the appearance, how agents authenticate and where `claude` is. The
/// default device and budgets join them (docs/09-macos-app.md, Scenes).
public struct SettingsView: View {
  @AppStorage(Appearance.storageKey) private var appearance = Appearance.standard
  @State private var agents: AgentSignInModel

  public init(agents: some AgentAccess) {
    _agents = State(initialValue: AgentSignInModel(access: agents))
  }

  public var body: some View {
    Form {
      Picker("Appearance", selection: $appearance) {
        ForEach(Appearance.allCases, id: \.self) { appearance in
          Text(appearance.title).tag(appearance)
        }
      }
      .pickerStyle(.segmented)

      AgentSignInSection(model: agents)
    }
    .formStyle(.grouped)
    .frame(width: 560)
    .fixedSize(horizontal: false, vertical: true)
  }
}

#Preview {
  SettingsView(agents: PreviewAgentAccess())
}
