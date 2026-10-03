import CrampetDevice
import CrampetDriver
import Foundation

extension DriverClient {
  /// The app's screen, normalised (docs/05-device-layer.md §4), with refs numbered from
  /// `firstRef`.
  public func snapshot(of appID: String, generation: Int, firstRef: Int = 1) async throws
    -> Snapshot
  {
    let raw = try await send(.snapshot, SnapshotPayload(appId: appID))
    return Snapshot(raw, generation: generation, appID: appID, takenAt: Date(), firstRef: firstRef)
  }
}
