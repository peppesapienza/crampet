import CrampetDesignSystem
import CrampetEngine
import CrampetWorkspace
import SwiftUI

// DesignSystem never sees the domain (ADR-0014): run states map to its tones here.

extension RunViewState {
  /// The phase while the session runs, then the run's verdict (`RunOutcome`), as the CLI gives it.
  /// A session whose process died has no verdict: it says so.
  var statusTitle: LocalizedStringKey {
    if phase == .abandoned { return "Abandoned" }
    return switch outcome {
    case .passed: "Passed"
    case .failed: "\(failedFlowCount) Failed"
    case .error: "Error"
    case .cancelled: "Cancelled"
    case nil:
      switch phase {
      case .queued: "Queued"
      case .building: "Building"
      case .preparingDevice: "Preparing Device"
      case .executing: "Executing"
      // A session in a terminal phase always has an outcome.
      case .completed, .error, .cancelled, .abandoned: "Ended"
      }
    }
  }

  var statusTone: StatusTone {
    if phase == .abandoned { return .attention }
    return switch outcome {
    case .passed: .pass
    case .failed, .error: .fail
    case .cancelled: .neutral
    case nil: phase == .queued ? .neutral : .running
    }
  }
}

extension RunViewState {
  /// What ran: the flow's name, or how many flows; `nil` before one has started.
  var title: String? {
    switch self.flows.count {
    case 0: nil
    case 1: name(of: self.flows[0].id) ?? self.flows[0].id.rawValue
    case let count: "\(count) flows"
    }
  }

  /// `From the CLI · env local · iPhone 17 · iOS 27.0 · en_US · heal off`, once the device is
  /// ready; what's known before then.
  var setupLine: String { setupLine(timeZone: .current, locale: .current) }

  /// The setup line with its start time in `timeZone` and `locale`: the prototype's export fixes
  /// them, so it reads the same on every Mac.
  func setupLine(timeZone: TimeZone, locale: Locale) -> String {
    guard let setup = self.run?.setup else {
      let style = Date.FormatStyle(
        date: .abbreviated, time: .shortened, locale: locale, timeZone: timeZone)
      return self.startedAt.map { "Started \($0.formatted(style))" } ?? "Waiting for the log"
    }
    let trigger =
      switch setup.trigger {
      case .cli: "From the CLI"
      case .app: "From the app"
      case .ci: "From CI"
      }
    return [
      trigger, setup.environment.map { "env \($0)" }, setup.deviceName,
      "\(setup.osName) \(setup.osVersion)", setup.locale.description,
      "heal \(setup.healMode.rawValue)",
    ].compactMap(\.self).joined(separator: " · ")
  }

  enum PhaseMark: Equatable {
    case done
    /// The phase the session is in.
    case now
    /// Where an error stopped it.
    case failed
    /// Where a cancel stopped it, or its process died.
    case stopped
    case pending
  }

  /// The rail's phases, from Queued to Completed, each marked by how far the session got.
  var phaseMarks: [(title: LocalizedStringKey, mark: PhaseMark)] {
    let phases: [(SessionState, LocalizedStringKey)] = [
      (.queued, "Queued"), (.building, "Building"), (.preparingDevice, "Preparing Device"),
      (.executing, "Executing"),
    ]
    let reached = phases.firstIndex { $0.0 == reachedPhase } ?? 0
    let marks = phases.enumerated().map { index, phase in
      let mark: PhaseMark =
        if index < reached {
          .done
        } else if index > reached {
          .pending
        } else {
          switch self.phase {
          case .completed: .done
          case .error: .failed
          case .cancelled, .abandoned: .stopped
          case .queued, .building, .preparingDevice, .executing: .now
          }
        }
      return (title: phase.1, mark: mark)
    }
    return marks + [(title: "Completed", mark: self.phase == .completed ? .done : .pending)]
  }
}

extension SessionEvent.LogLevel {
  var color: Color {
    switch self {
    case .debug: .inkSubtle
    case .info: .running
    case .warning: .attention
    case .error: .fail
    }
  }
}

extension RunViewState.FlowProgress {
  var statusTitle: LocalizedStringKey {
    LocalizedStringKey(result?.status.title ?? (isStopped ? "Stopped" : "Running"))
  }

  var tone: StatusTone { result?.status.tone ?? (isStopped ? .neutral : .running) }
}

extension RunViewState.StepProgress {
  var tone: StatusTone {
    switch result?.status {
    case nil: isStopped ? .neutral : .running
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
