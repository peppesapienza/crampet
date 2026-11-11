import CrampetAgents
import CrampetDevice
import CrampetDeviceIOS
import CrampetPrimitives
import CrampetProjects
import Foundation

extension Engine {
  /// The adapters Engine's use cases reach the platform through. The app and the CLI get the real
  /// ones from `Engine(configuration:)`; tests pass fakes to `init(configuration:adapters:)`, which
  /// stays internal so composing adapters remains Engine's job (D44).
  struct Adapters: Sendable {
    /// What builds, boots and drives apps, per platform (ADR-0008); v1 has iOS's.
    let platforms: [Platform: PlatformAdapters]
    let xcode: any XcodeProjectReader
    let apiKeys: any APIKeyStore
    let agentSecrets: any AgentSecretStore
    let loginShell: any LoginShellReading
    /// What agents run on; `nil` for `claude` as `ClaudeSetup` finds it. Tests script one.
    let agents: (any AgentBackend)?

    /// iOS's adapters, the only platform v1 runs.
    init(
      builds: some BuildStrategy, devices: some DeviceLifecycle, xcode: some XcodeProjectReader,
      drivers: some DriverLauncher, apiKeys: some APIKeyStore,
      agentSecrets: some AgentSecretStore, loginShell: some LoginShellReading,
      agents: (any AgentBackend)? = nil
    ) {
      platforms = [.ios: PlatformAdapters(builds: builds, devices: devices, drivers: drivers)]
      self.xcode = xcode
      self.apiKeys = apiKeys
      self.agentSecrets = agentSecrets
      self.loginShell = loginShell
      self.agents = agents
    }

    /// - Throws: `UNSUPPORTED` for a platform Crampet can't run apps on yet.
    func on(_ platform: Platform) throws -> PlatformAdapters {
      guard let adapters = platforms[platform] else {
        throw CrampetError(
          code: .unsupported, message: "Crampet can't run \(platform.rawValue) apps yet",
          hint: "It runs \(platforms.keys.map(\.rawValue).sorted().joined(separator: ", "))")
      }
      return adapters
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
        apiKeys: KeychainAPIKeyStore(), agentSecrets: KeychainAgentSecretStore(),
        loginShell: LoginShell(environment: configuration.environment))
    }
  }

  /// One platform's adapters: its build tool, its devices and its UI driver.
  struct PlatformAdapters: Sendable {
    let builds: any BuildStrategy
    let devices: any DeviceLifecycle
    let drivers: any DriverLauncher

    init(builds: some BuildStrategy, devices: some DeviceLifecycle, drivers: some DriverLauncher) {
      self.builds = builds
      self.devices = devices
      self.drivers = drivers
    }
  }
}
