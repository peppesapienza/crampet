import CrampetDevice
import CrampetDriver
import Foundation

extension DriverClient {
  /// The app's screen, normalised (docs/device-layer/snapshot-normalisation.md). `generation` scopes the refs.
  /// Without `includingSystemSurfaces` the driver skips its SpringBoard query and `system` is empty.
  public func snapshot(
    of appID: String, generation: Int, includingSystemSurfaces: Bool = true
  ) async throws -> Snapshot {
    let raw = try await send(
      .snapshot, SnapshotPayload(appId: appID, includeSystemSurfaces: includingSystemSurfaces))
    return Snapshot(raw, generation: generation, appID: appID, takenAt: .now)
  }
}
