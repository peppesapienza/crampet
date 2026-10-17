import CrampetDevice
import CrampetDeviceIOS
import CrampetProjects
import Foundation

extension Engine {
  /// The adapters Engine's use cases reach the platform through. The app and the CLI get the real
  /// ones from `Engine(configuration:)`; tests pass fakes to `init(configuration:adapters:)`, which
  /// stays internal so composing adapters remains Engine's job (D44).
  struct Adapters: Sendable {
    let devices: any DeviceLifecycle
    let xcode: any XcodeProjectReader

    init(devices: some DeviceLifecycle, xcode: some XcodeProjectReader) {
      self.devices = devices
      self.xcode = xcode
    }

    /// The iOS adapters.
    static func live(store: URL) -> Adapters {
      Adapters(devices: SimctlLifecycle(), xcode: XcodebuildProjectReader())
    }
  }
}
