import CrampetAgentTools
import CrampetDevice
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import CrampetSecrets
import Foundation

// A device session without an agent (docs/08-interfaces.md §4, `crampet device`): the same
// preparation as a run, then the device tools an agent gets, called from outside. `crampet mcp`
// (#60) serves these same tools over MCP.

extension Engine {
  /// Prepares a device the way a run does (boots the simulator, builds and installs the app,
  /// starts the driver), launches the app and returns the device tools on it. The caller stops it
  /// with `DeviceWorkbench.stop()`.
  ///
  /// - Throws: `CONFIG_INVALID` when `crampet.yaml` pins no device or an invalid one, or the
  ///   environment's file isn't dotenv; `INVALID_ARGS` for an environment the project doesn't
  ///   declare; `UNSUPPORTED` for a platform Crampet can't run yet; `BUILD_FAILED`,
  ///   `TOOLCHAIN_MISSING`, `DEVICE_NOT_FOUND`, `DRIVER_START_FAILED` and `APP_NOT_RUNNING` when
  ///   the build, the simulator, the driver or the app's launch fails.
  public func openDevice(_ project: Project, _ request: DeviceRequest = DeviceRequest())
    async throws -> DeviceWorkbench
  {
    guard let platform = project.config.targets.platforms.first else {
      throw CrampetError(code: .configInvalid, message: "crampet.yaml has no target to run")
    }
    let target = try project.config.targets.target(for: platform)
    let adapters = try self.adapters.on(platform)
    let spec = try DeviceSpec(
      simulator: request.device, locale: request.locale, config: project.config.device)
    let file = try request.environment.map { try self.file(of: $0, in: project) }
    let provider = ProjectSecrets(file: file, environment: environment)
    // Read once: what the driver's log hides is what `fill_secret` may type (D43).
    let redaction = SecretRedaction(try provider.values())

    let folder = SessionStore(location: configuration.store).folder(
      for: SessionID(), of: project.id)
    let log = folder.artifacts.appending(path: "driver.log")
    try FileManager.default.createDirectory(
      at: log.deletingLastPathComponent(), withIntermediateDirectories: true)

    let prepared = try await prepareDevice(
      of: project, platform: platform, spec: spec, driverLog: log, redaction: redaction)
    let (info, build, driver) = (prepared.info, prepared.build, prepared.driver)
    do {
      try await adapters.devices.launch(
        target.appID, on: info.id, arguments: request.launchArguments, environment: [:])
      let session = DeviceSession(appID: target.appID, driver: driver.ui)
      // A launch returns before the driver sees the app.
      try await session.waitUntilForeground(timeout: .seconds(15))
      let relauncher = LifecycleRelauncher(
        lifecycle: adapters.devices, device: info.id, appID: target.appID, build: build.artifact,
        arguments: request.launchArguments)
      // No `dangerousLabels`: a person types these calls, which is the confirmation they ask for.
      let tools = DeviceTools(session: session, relauncher: relauncher, secrets: provider)
      return DeviceWorkbench(
        device: info, appID: target.appID, driver: driver, driverLog: log,
        folder: folder.url, tools: try tools.tools(), scope: tools.scope)
    } catch {
      // Cleanup outlives a cancel, as in a run's.
      await Task { await driver.stop() }.value
      throw error
    }
  }
}
