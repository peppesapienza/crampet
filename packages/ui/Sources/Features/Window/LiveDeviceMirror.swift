import CrampetDesignSystem
import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// A session's device live (D62). It streams only while it is on screen, so hiding the inspector
/// or leaving the session stops the capture, and not while `isPaused`.
struct LiveDeviceMirror<Accessory: View>: View {
  let session: SessionID
  /// The share of the screen's pixels to ask the driver for: 0.33 reads in the inspector, 0.5 is
  /// sharp in the focus view.
  let scale: Double
  /// The session is over (the sidebar lists it as ended): there is no device to wait for.
  var isSessionOver = false
  /// Another mirror shows the device meanwhile, so one capture serves it.
  var isPaused = false
  /// Sits on the status row's trailing edge.
  let accessory: Accessory
  @State private var model: DeviceMirrorModel

  init(
    devices: some DeviceStreaming, session: SessionID, scale: Double, isSessionOver: Bool = false,
    isPaused: Bool = false, @ViewBuilder accessory: () -> Accessory
  ) {
    self.accessory = accessory()
    self.session = session
    self.scale = scale
    self.isSessionOver = isSessionOver
    self.isPaused = isPaused
    _model = State(initialValue: DeviceMirrorModel(devices: devices))
  }

  var body: some View {
    DeviceMirror(jpeg: model.jpeg, pixelSize: model.pixelSize, status: status) { accessory }
      .task(id: StreamKey(session: session, isStreaming: isStreaming)) {
        guard isStreaming else { return }
        await model.mirror(session, scale: scale)
      }
  }

  private var isStreaming: Bool { !isSessionOver && !isPaused }

  private var status: DeviceMirrorStatus {
    if isSessionOver && model.jpeg == nil { return .ended }
    return switch model.phase {
    case .waiting: .waiting
    case .live: .live(framesPerSecond: model.framesPerSecond)
    case .stopped: .stopped
    case .ended: .ended
    case .unavailable(let error): .unavailable(error.message)
    }
  }

  private struct StreamKey: Hashable {
    let session: SessionID
    let isStreaming: Bool
  }
}

extension LiveDeviceMirror where Accessory == EmptyView {
  init(
    devices: some DeviceStreaming, session: SessionID, scale: Double, isSessionOver: Bool = false,
    isPaused: Bool = false
  ) {
    self.init(
      devices: devices, session: session, scale: scale, isSessionOver: isSessionOver,
      isPaused: isPaused
    ) { EmptyView() }
  }
}

#if DEBUG
  #Preview("Recorded frames, dark") {
    LiveDeviceMirror(
      devices: FrameReplay.fixture("fixture-flows"), session: SessionID(), scale: 0.33
    )
    .frame(width: 260)
    .padding(Space.lg)
    .background(.sidebar)
    .preferredColorScheme(.dark)
  }

  #Preview("Recorded frames, light") {
    LiveDeviceMirror(
      devices: FrameReplay.fixture("fixture-flows"), session: SessionID(), scale: 0.33
    )
    .frame(width: 260)
    .padding(Space.lg)
    .background(.sidebar)
    .preferredColorScheme(.light)
  }
#endif
