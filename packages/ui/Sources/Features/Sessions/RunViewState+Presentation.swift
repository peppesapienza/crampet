import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

// DesignSystem never sees the domain (ADR-0014): run states map to its tones here.

extension RunViewState {
  /// The phase while the session runs, then the run's verdict (`RunOutcome`), as the CLI gives it.
  var statusTitle: LocalizedStringKey {
    switch outcome {
    case .passed: "Passed"
    case .failed: "Failed"
    case .error: "Error"
    case .cancelled: "Cancelled"
    case nil:
      switch phase {
      case .queued: "Queued"
      case .building: "Building"
      case .preparingDevice: "Preparing Device"
      case .executing: "Executing"
      // A session in a terminal phase always has an outcome.
      case .completed, .error, .cancelled: "Ended"
      }
    }
  }

  var statusTone: StatusTone {
    switch outcome {
    case .passed: .pass
    case .failed, .error: .fail
    case .cancelled: .neutral
    case nil: phase == .queued ? .neutral : .running
    }
  }
}

extension RunViewState.FlowProgress {
  var statusTitle: LocalizedStringKey {
    switch result?.status {
    case nil: "Running"
    case .passed: "Passed"
    case .failed: "Failed"
    case .error: "Error"
    }
  }

  var tone: StatusTone {
    switch result?.status {
    case nil: .running
    case .passed: .pass
    case .failed, .error: .fail
    }
  }
}

extension RunViewState.StepProgress {
  var tone: StatusTone {
    switch result?.status {
    case nil: .running
    case .passed: .pass
    case .failed: .fail
    case .skipped: .neutral
    }
  }
}

extension Duration {
  /// `1.2s`, `2m 5.0s`: a step's or flow's time at a glance.
  var brief: String {
    formatted(
      .units(allowed: [.minutes, .seconds], width: .narrow, fractionalPart: .show(length: 1)))
  }
}
