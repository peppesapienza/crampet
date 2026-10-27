import CrampetDesignSystem
import CrampetEngine
import Foundation

extension SessionSummary {
  /// The Result column: where a running session is, or how it ended, as the prototype words it.
  var resultTitle: String {
    switch state {
    case .queued: "Queued"
    case .building: "Building"
    case .preparingDevice: "Preparing"
    case .executing: "Executing"
    case .error: "Error"
    case .cancelled: "Cancelled"
    case .abandoned: "Abandoned"
    case .completed:
      switch flows.count(where: { $0.status != .passed }) {
      case 0: "Passed"
      case let failed: "\(failed) failed"
      }
    }
  }

  /// The Flows column: how many of the flows that finished passed, `5/6`.
  var flowsText: String {
    flows.isEmpty ? "–" : "\(flows.count { $0.status == .passed })/\(flows.count)"
  }

  /// How long it ran, `nil` while it does.
  var duration: Duration? {
    endedAt.map { .seconds($0.timeIntervalSince(startedAt)) }
  }
}
