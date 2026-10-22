import CrampetEngine
import SwiftUI

extension SessionSummary {
  var title: String {
    startedAt.formatted(date: .abbreviated, time: .shortened)
  }

  var systemImage: String {
    switch state {
    case .completed: "checkmark.circle"
    case .error: "exclamationmark.circle"
    case .cancelled: "stop.circle"
    case .queued, .building, .preparingDevice, .executing: "play.circle"
    }
  }
}
