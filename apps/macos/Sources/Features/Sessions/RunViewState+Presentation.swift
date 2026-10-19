import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

// DesignSystem never sees the domain (ADR-0014): run states map to its tones here.

extension RunViewState {
  var phaseTitle: LocalizedStringKey {
    switch phase {
    case .queued: "Queued"
    case .building: "Building"
    case .preparingDevice: "Preparing Device"
    case .executing: "Executing"
    case .completed: "Completed"
    case .error: "Error"
    case .cancelled: "Cancelled"
    }
  }

  var phaseTone: StatusTone {
    switch phase {
    case .queued, .cancelled: .neutral
    case .building, .preparingDevice, .executing: .running
    // A run completes when its flows have run, whether or not they passed.
    case .completed: failedFlowCount > 0 ? .fail : .pass
    case .error: .fail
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
