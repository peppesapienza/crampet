import CrampetDevice
import CrampetPrimitives
import Foundation

/// The `DriverLauncher` port on CrampetDriver: an install's built products, or `DriverBuild` from
/// sources into `cacheRoot`, then `DriverProcess` on the device, talked to through
/// `XCUITestUIDriver`.
public struct XCUITestDriverLauncher: DriverLauncher {
  public let cacheRoot: URL
  /// Only `CRAMPET_DRIVER_SOURCES` of the environment it's given, which may hold secrets: a run
  /// uses the driver `doctor` reports.
  let sourcesOverride: [String: String]

  public init(
    cacheRoot: URL = DriverBuild.defaultCacheRoot,
    environment: [String: String] = ProcessInfo.processInfo.environment
  ) {
    self.cacheRoot = cacheRoot
    sourcesOverride = environment.filter { $0.key == DriverBuild.sourcesVariable }
  }

  public func build() async throws -> URL {
    let sources = try DriverBuild.locateSources(environment: sourcesOverride)
    if let products = sources.products { return products.xctestrun }
    return try await DriverBuild(sourceRoot: sources.root, cacheRoot: cacheRoot).build().xctestrun
  }

  public func start(
    _ driver: URL, on device: DeviceID, log: URL, redacting redaction: SecretRedaction
  ) async throws -> any LaunchedDriver {
    let process = DriverProcess(xctestrun: driver, device: device, log: log, redacting: redaction)
    do {
      return Launched(process: process, ui: XCUITestUIDriver(client: try await process.start()))
    } catch {
      await process.stop()
      throw error
    }
  }

  private struct Launched: LaunchedDriver {
    let process: DriverProcess
    let ui: any UIDriver

    func hasExited() async -> Bool {
      if case .exited = await process.state { true } else { false }
    }

    func stop() async {
      await process.stop()
    }
  }
}
