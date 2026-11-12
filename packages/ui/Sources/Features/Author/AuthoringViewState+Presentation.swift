import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

// DesignSystem never sees the domain (ADR-0014): authoring states map to its tones here.

extension AuthoringViewState {
  var statusTitle: LocalizedStringKey {
    switch phase {
    case nil, .planning: "Planning"
    case .awaitingPlanReview: "Review the Plan"
    case .preparing: "Preparing"
    case .exploring: "Exploring"
    case .needsInput: "Needs Input"
    case .awaitingReview: "Review the Recording"
    case .synthesizing: "Writing"
    case .verifying: "Verifying"
    case .awaitingSave: "Ready to Save"
    case .done: "Saved"
    case .failed: "Failed"
    case .cancelled: "Cancelled"
    }
  }

  var statusTone: StatusTone {
    switch phase {
    case nil, .planning, .preparing, .exploring, .synthesizing, .verifying: .running
    case .awaitingPlanReview, .needsInput, .awaitingReview, .awaitingSave: .attention
    case .done: .pass
    case .failed: .fail
    case .cancelled: .neutral
    }
  }

  /// `authored.sign-in · env staging · claude-sonnet-5-5 · $0.02`: what's known so far.
  var setupLine: String {
    let cost = costUSD > 0 ? costUSD.dollars : nil
    let parts = [flowID?.rawValue, environment.map { "env \($0)" }, currentModel, cost]
    let line = parts.compactMap(\.self).joined(separator: " · ")
    return line.isEmpty ? "Waiting for the log" : line
  }

  /// The rail's stages, from the plan to the save, each marked by how far the session got.
  var stageMarks: [(title: LocalizedStringKey, mark: RunViewState.PhaseMark)] {
    let stages: [(LocalizedStringKey, [Phase])] = [
      ("Plan", [.planning, .awaitingPlanReview]), ("Prepare", [.preparing]),
      ("Explore", [.exploring, .needsInput]), ("Review", [.awaitingReview]),
      ("Write", [.synthesizing]), ("Verify", [.verifying]), ("Save", [.awaitingSave]),
    ]
    let reached = stages.firstIndex { $0.1.contains(reachedPhase) } ?? 0
    return stages.enumerated().map { index, stage in
      let mark: RunViewState.PhaseMark =
        if phase == .done || index < reached {
          .done
        } else if index > reached {
          .pending
        } else {
          switch phase {
          case .failed: .failed
          case .cancelled: .stopped
          default: .now
          }
        }
      return (title: stage.0, mark: mark)
    }
  }
}

extension AuthoringViewState.Phase {
  /// The timeline's line when the session reaches the phase.
  var timelineTitle: LocalizedStringKey {
    switch self {
    case .preparing: "Building the app and preparing the simulator"
    case .exploring: "Exploring"
    case .synthesizing: "Writing the flow from the recording"
    case .verifying: "Verifying the draft from a clean launch"
    case .done: "Done"
    case .failed: "The session failed"
    case .cancelled: "Cancelled; nothing was saved"
    case .planning, .awaitingPlanReview, .needsInput, .awaitingReview, .awaitingSave: ""
    }
  }
}

extension AuthoringViewState.Action {
  /// `tap #home.continue`, `fill #signIn.email “qa@example.com”`.
  var words: String { [tool, target, detail].compactMap(\.self).joined(separator: " ") }

  var color: Color {
    switch outcome {
    case .changed, .unchanged: .inkSubtle
    case .timedOut: .attention
    case .failed: .fail
    }
  }

  /// Why it didn't change the screen, in a few words; `nil` when it did.
  var outcomeNote: String? {
    switch outcome {
    case .changed: nil
    case .unchanged: "nothing changed"
    case .timedOut: "timed out"
    case .failed:
      "refused: \(message?.split(whereSeparator: \.isNewline).first.map(String.init) ?? "")"
    }
  }
}

extension AuthoringViewState.Verification {
  var verdict: String {
    let duration = Duration.milliseconds(durationMs).brief
    return switch status {
    case .passed: "Passed from a clean launch in \(duration)"
    case .failed, .error:
      """
      Failed\(stoppedAt.map { " at \($0)" } ?? ""): \(error?.message ?? status.rawValue)
      """
    }
  }
}

extension String {
  /// `operator` as `Operator`, for a role's name in a sentence.
  var roleTitle: String { prefix(1).uppercased() + dropFirst() }
}

extension Double {
  /// `$0.02`: what an agent spent, as `crampet author` prints it.
  var dollars: String { String(format: "$%.2f", self) }
}
