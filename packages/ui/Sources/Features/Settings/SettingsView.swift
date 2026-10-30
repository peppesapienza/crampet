import CrampetWorkspace
import SwiftUI

/// The `Settings` scene: the appearance. How agents sign in is on each project window's Agents
/// screen (#197), beside the roles that use them; the default device and budgets join here later
/// (docs/09-macos-app.md, Scenes).
public struct SettingsView: View {
  @AppStorage(Appearance.storageKey) private var appearance = Appearance.standard

  public init() {}

  public var body: some View {
    Form {
      Picker("Appearance", selection: $appearance) {
        ForEach(Appearance.allCases, id: \.self) { appearance in
          Text(appearance.title).tag(appearance)
        }
      }
      .pickerStyle(.segmented)

      Section {
        Text("Agents and how they sign in are on the Agents screen of a project window.")
          .foregroundStyle(.secondary)
      }
    }
    .formStyle(.grouped)
    .frame(width: 560)
    .fixedSize(horizontal: false, vertical: true)
  }
}

#Preview {
  SettingsView()
}
