import CrampetWorkspace
import SwiftUI

/// The `Settings` scene. Claude sign-in, the `claude` path, the default device and budgets join
/// the appearance later (docs/09-macos-app.md, Scenes).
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
    }
    .formStyle(.grouped)
    .frame(width: 460)
    .fixedSize(horizontal: false, vertical: true)
  }
}

#Preview {
  SettingsView()
}
