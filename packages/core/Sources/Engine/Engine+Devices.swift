import CrampetDevice
import CrampetDeviceIOS

extension Engine {
  /// The simulators a run can pick, for the app's device picker: those that can boot, whatever
  /// their state. `crampet.yaml`'s pinned model is used when a run names none.
  ///
  /// - Throws: `DEVICE_NOT_FOUND` when there is none, with how to get one.
  public func simulators() async throws -> [DeviceInfo] {
    try await adapters.on(.ios).devices.available()
  }
}
