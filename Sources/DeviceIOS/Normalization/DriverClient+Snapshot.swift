import CrampetDevice
import CrampetDriver
import Foundation

extension DriverClient {
  /// The app's screen, normalised (docs/05-device-layer.md §4). `generation` scopes the refs.
  public func snapshot(of appID: String, generation: Int) async throws -> Snapshot {
    let raw = try await send(.snapshot, SnapshotPayload(appId: appID))
    return Snapshot(raw, generation: generation, appID: appID, takenAt: Date())
  }
}
