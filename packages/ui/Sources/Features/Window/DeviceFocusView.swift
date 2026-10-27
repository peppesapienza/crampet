import CrampetDesignSystem
import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// The device larger (D62): a sheet over the project window, so the run goes on behind it.
/// Closing it ends only this stream.
struct DeviceFocusView: View {
  let devices: any DeviceStreaming
  let session: SessionID
  @Environment(\.dismiss) private var dismiss

  /// Sharp at this size where the inspector's 0.33 isn't (spike #134).
  static let scale = 0.5

  var body: some View {
    VStack(spacing: Space.md) {
      HStack {
        Text("Device").font(.headline)
        Spacer()
        Button("Done") { dismiss() }
          .buttonStyle(.crampet(.secondary))
          .keyboardShortcut(.cancelAction)
      }
      LiveDeviceMirror(devices: devices, session: session, scale: Self.scale)
    }
    .padding(Space.lg)
    .frame(minWidth: 360, idealWidth: 420, minHeight: 640, idealHeight: 860)
    .background(.canvas)
  }
}
