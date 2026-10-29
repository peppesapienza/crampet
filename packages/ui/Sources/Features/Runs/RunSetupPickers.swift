import CrampetDesignSystem
import CrampetDevice
import CrampetWorkspace
import SwiftUI

/// The toolbar's environment picker: `Env local ⌄`, as the prototype's.
struct EnvironmentPicker: View {
  @Bindable var setup: RunSetupModel

  var body: some View {
    PickerPill(label: "Env", value: setup.environment ?? "none") {
      Picker("Environment", selection: $setup.environment) {
        Text("None").tag(String?.none)
        if !setup.environments.isEmpty { Divider() }
        ForEach(setup.environments, id: \.self) { Text($0).tag(String?.some($0)) }
      }
      .pickerStyle(.inline)
    }
    .help("The environment a run takes its variables and secrets from")
  }
}

/// The toolbar's device picker: `Device iPhone 17 ⌄`. The first choice is the model
/// `crampet.yaml` pins.
struct DevicePicker: View {
  @Bindable var setup: RunSetupModel

  var body: some View {
    PickerPill(label: "Device", value: setup.deviceTitle) {
      Picker("Device", selection: $setup.device) {
        Text(setup.pinnedModel.map { "\($0) (crampet.yaml)" } ?? "From crampet.yaml")
          .tag(DeviceID?.none)
        if !setup.devices.isEmpty { Divider() }
        ForEach(setup.devices, id: \.id) { device in
          Text("\(device.name) · \(device.osName) \(device.osVersion.description)")
            .tag(DeviceID?.some(device.id))
        }
      }
      .pickerStyle(.inline)
    }
    .help(setup.devicesFailure?.message ?? "The simulator a run uses")
  }
}

/// A menu drawn as the prototype's picker: its label in muted type, then the choice.
private struct PickerPill<Choices: View>: View {
  let label: LocalizedStringKey
  let value: String
  @ViewBuilder let choices: Choices

  var body: some View {
    Menu {
      choices
    } label: {
      HStack(spacing: Space.xs + Space.xxs) {
        Text(label).foregroundStyle(.inkSubtle)
        Text(value).foregroundStyle(.inkMuted)
        Image(systemName: "chevron.down").imageScale(.small).foregroundStyle(.inkSubtle)
      }
      .font(.callout)
      .lineLimit(1)
      .padding(.horizontal, Space.sm + Space.xxs)
      .frame(height: 28)
      .background(.surface, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
      .overlay {
        RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
          .strokeBorder(.hairline, lineWidth: Stroke.hairline)
      }
    }
    .menuStyle(.button)
    .buttonStyle(.plain)
    .menuIndicator(.hidden)
    .fixedSize()
  }
}

extension View {
  /// Says why a run didn't start, wherever in the window it was asked for.
  func runStartFailure(_ setup: RunSetupModel) -> some View {
    modifier(RunStartFailureAlert(setup: setup))
  }
}

private struct RunStartFailureAlert: ViewModifier {
  @Bindable var setup: RunSetupModel

  func body(content: Content) -> some View {
    content.alert(
      "Can't Start the Run",
      isPresented: Binding(
        get: { setup.startFailure != nil },
        set: { if !$0 { setup.startFailure = nil } })
    ) {
      Button("OK") {}
    } message: {
      if let failure = setup.startFailure {
        Text([failure.message, failure.hint].compactMap(\.self).joined(separator: "\n"))
      }
    }
  }
}
