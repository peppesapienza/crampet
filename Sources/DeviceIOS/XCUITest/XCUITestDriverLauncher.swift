import CrampetDevice
import CrampetPrimitives
import Foundation

/// The `DriverLauncher` port on CrampetDriver: `DriverBuild` into `cacheRoot`, then `DriverProcess`
/// on the device, talked to through `XCUITestUIDriver`.
public struct XCUITestDriverLauncher: DriverLauncher {
  public let cacheRoot: URL

  public init(cacheRoot: URL = DriverBuild.defaultCacheRoot) {
    self.cacheRoot = cacheRoot
  }

  public func build() async throws -> URL {
    // The checkout's sources, as `doctor` builds them, until O1 (#14) decides.
    let build = DriverBuild(sourceRoot: try DriverBuild.defaultSourceRoot(), cacheRoot: cacheRoot)
    return try await build.build().xctestrun
  }

  public func start(_ driver: URL, on device: DeviceID, log: URL) async throws
    -> any LaunchedDriver
  {
    let process = DriverProcess(xctestrun: driver, device: device, log: log)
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
