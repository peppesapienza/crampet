import CrampetDevice
import CrampetPrimitives
import CrampetProjects
import Foundation

/// A device ready to be driven: booted, the app installed, the driver up.
struct PreparedDevice: Sendable {
  let info: DeviceInfo
  let build: Build
  let driver: any LaunchedDriver
}

extension Engine {
  /// What a run and a device session both start from: boots `spec`, builds the app and the driver,
  /// installs the app and starts the driver. On failure nothing is left running.
  ///
  /// - Parameters:
  ///   - driverLog: Where the driver's log goes.
  ///   - redaction: What the driver's log hides (D43).
  ///   - building: Called before the build starts.
  ///   - preparingDevice: Called once the builds are done, before the device is touched.
  @concurrent
  nonisolated func prepareDevice(
    of project: Project, platform: Platform, spec: DeviceSpec, driverLog: URL,
    redaction: SecretRedaction, building: @Sendable () async throws -> Void = {},
    preparingDevice: @Sendable () async throws -> Void = {}
  ) async throws -> PreparedDevice {
    let adapters = try self.adapters.on(platform)
    let (lifecycle, drivers) = (adapters.devices, adapters.drivers)
    try await building()
    // Booting needs neither build, and a cold boot takes as long as a build.
    async let booted = lifecycle.boot(spec)
    async let builtDriver = drivers.build()
    let build = try await self.build(project, platform: platform, force: false)
    let driverBuild = try await builtDriver

    try await preparingDevice()
    let info = try await booted
    try await lifecycle.install(build.artifact, on: info.id)
    let driver = try await drivers.start(
      driverBuild, on: info.id, log: driverLog, redacting: redaction)
    return PreparedDevice(info: info, build: build, driver: driver)
  }
}
