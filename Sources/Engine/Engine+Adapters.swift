import CrampetDevice
import CrampetDeviceIOS
import CrampetProjects
import Foundation

extension Engine {
  /// The adapters Engine's use cases reach the platform through. The app and the CLI get the real
  /// ones from `Engine(configuration:)`; tests pass fakes to `init(configuration:adapters:)`, which
  /// stays internal so composing adapters remains Engine's job (D44).
  struct Adapters: Sendable {
    let builds: any BuildStrategy
    let devices: any DeviceLifecycle
    let xcode: any XcodeProjectReader

    init(
      builds: some BuildStrategy, devices: some DeviceLifecycle, xcode: some XcodeProjectReader
    ) {
      self.builds = builds
      self.devices = devices
      self.xcode = xcode
    }

    /// The iOS adapters, building into `<store>/builds` so a test's store keeps its builds too.
    static func live(store: URL) -> Adapters {
      Adapters(
        builds: XcodeBuildStrategy(
          buildsRoot: store.appending(path: "builds", directoryHint: .isDirectory)),
        devices: SimctlLifecycle(), xcode: XcodebuildProjectReader())
    }
  }
}
