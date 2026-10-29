import CrampetDevice
import CrampetEngine
import Foundation

extension Engine: EvidenceReading {
  public nonisolated func snapshot(at url: URL) async throws -> Snapshot {
    try Engine.snapshot(at: url)
  }
}
