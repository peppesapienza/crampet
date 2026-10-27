import CrampetDevice
import CrampetPrimitives

extension Engine {
  /// The simulators a run can pick, for the app's device picker: those that can boot, whatever
  /// their state. `crampet.yaml`'s pinned model is used when a run names none.
  ///
  /// - Throws: `DEVICE_NOT_FOUND` when there is none, with how to get one.
  public func simulators() async throws -> [DeviceInfo] {
    let devices = try adapters.on(.ios).devices
    let available = try await devices.list().filter(\.isAvailable)
    guard !available.isEmpty else {
      throw CrampetError(
        code: .deviceNotFound, message: "No iOS simulator is available",
        hint: "Create one in Xcode ▸ Window ▸ Devices and Simulators")
    }
    return available
  }
}
