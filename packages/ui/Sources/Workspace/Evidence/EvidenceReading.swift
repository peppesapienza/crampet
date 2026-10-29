import CrampetDevice
import CrampetEngine
import CrampetExecution
import CrampetPrimitives
import Foundation

/// What the Evidence tab needs from Engine: a session's files, a snapshot's contents and the last
/// green run's. The engine conforms (`Engine+EvidenceReading.swift`); previews and tests fake it.
public protocol EvidenceReading: Sendable {
  func evidence(of session: SessionID) async throws -> SessionEvidence
  func snapshot(at url: URL) async throws -> Snapshot
  func lastGreenEvidence(
    of flow: FlowID, at step: StepPath, comparedWith session: SessionID
  ) async throws -> LastGreenEvidence?
}
