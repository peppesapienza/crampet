import CrampetDevice
import CrampetEngine
import CrampetExecution
import CrampetPrimitives
import Foundation

/// Evidence held in memory, for previews and tests: files by path, the snapshots they hold and a
/// last green run. A file it has no snapshot for doesn't read.
public struct PreviewEvidence: EvidenceReading {
  private let files: [SessionEvidence.File]
  private let snapshots: [String: Snapshot]
  private let green: LastGreenEvidence?

  /// - Parameters:
  ///   - files: paths under `artifacts/` with their sizes.
  ///   - snapshots: by path, those under `artifacts/` and the last green run's.
  public init(
    folder: URL, files: [(path: String, bytes: Int)], snapshots: [String: Snapshot] = [:],
    lastGreen: LastGreenEvidence? = nil
  ) {
    self.files = files.map {
      SessionEvidence.File(
        path: $0.path, bytes: $0.bytes, url: folder.appending(path: "artifacts/\($0.path)"))
    }
    self.snapshots = snapshots
    green = lastGreen
  }

  public func evidence(of session: SessionID) async throws -> SessionEvidence {
    SessionEvidence(files: files)
  }

  public func snapshot(at url: URL) async throws -> Snapshot {
    let path = url.path(percentEncoded: false)
    guard let found = snapshots.first(where: { path.hasSuffix("/" + $0.key) })?.value else {
      throw CrampetError(code: .storageFailed, message: "No snapshot at \(path)")
    }
    return found
  }

  public func lastGreenEvidence(
    of flow: FlowID, at step: StepPath, comparedWith session: SessionID
  ) async throws -> LastGreenEvidence? {
    green.flatMap { $0.snapshot.path.hasPrefix(flow.rawValue + "/") ? $0 : nil }
  }
}
