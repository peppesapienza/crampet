import CrampetAgents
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
    let drivers: any DriverLauncher
    let apiKeys: any APIKeyStore

    init(
      builds: some BuildStrategy, devices: some DeviceLifecycle, xcode: some XcodeProjectReader,
      drivers: some DriverLauncher, apiKeys: some APIKeyStore
    ) {
      self.builds = builds
      self.devices = devices
      self.xcode = xcode
      self.drivers = drivers
      self.apiKeys = apiKeys
    }

    /// The iOS adapters, building into the configuration's store so a test's store keeps its
    /// builds too.
    static func live(_ configuration: EngineConfiguration) -> Adapters {
      Adapters(
        builds: XcodeBuildStrategy(
          buildsRoot: configuration.store.appending(path: "builds", directoryHint: .isDirectory)),
        devices: SimctlLifecycle(), xcode: XcodebuildProjectReader(),
        drivers: XCUITestDriverLauncher(
          cacheRoot: configuration.driverCache, environment: configuration.environment),
        apiKeys: KeychainAPIKeyStore())
    }
  }
}
