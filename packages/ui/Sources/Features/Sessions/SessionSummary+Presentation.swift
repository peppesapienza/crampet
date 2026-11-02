import CrampetDesignSystem
import CrampetEngine
import Foundation

extension SessionSummary {
  /// What ran, as the prototype names a session: the flow, or how many; the start time before
  /// any has finished.
  var title: String { title(timeZone: .current, locale: .current) }

  /// The title with a start time in `timeZone` and `locale`, as the prototype's export fixes them.
  func title(timeZone: TimeZone, locale: Locale) -> String {
    switch flows.count {
    case 0:
      startedAt.formatted(
        Date.FormatStyle(date: .abbreviated, time: .shortened, locale: locale, timeZone: timeZone))
    case 1: flows[0].id.rawValue
    case let count: "\(count) flows"
    }
  }

  /// `Run · 5 passed, 1 failed`: the kind, then where it is or how it ended.
  var statusLine: String {
    let status =
      switch state {
      case .queued, .building, .preparingDevice, .executing: "Running"
      case .error: "Error"
      case .cancelled: "Cancelled"
      case .abandoned: "Abandoned"
      case .completed: verdict
      }
    return "Run · \(status)"
  }

  var tone: StatusTone {
    switch state {
    case .queued, .building, .preparingDevice, .executing: .running
    case .error: .fail
    case .cancelled: .neutral
    case .abandoned: .attention
    case .completed: failedCount == 0 ? .pass : .fail
    }
  }

  var passedCount: Int { flows.count { $0.status == .passed } }
  var failedCount: Int { flows.count - passedCount }

  private var verdict: String {
    let (passed, failed) = (passedCount, failedCount)
    return switch (passed, failed) {
    case (0, 0): "No flows"
    case (_, 0): "\(passed) passed"
    case (0, _): "\(failed) failed"
    default: "\(passed) passed, \(failed) failed"
    }
  }
}

extension Date {
  /// `now`, `4m`, `2h`, `3d`, then the date: a sidebar row's age, as the prototype writes it.
  func age(at now: Date, timeZone: TimeZone = .current, locale: Locale = .current) -> String {
    let seconds = max(0, now.timeIntervalSince(self))
    return switch seconds {
    case ..<60: "now"
    case ..<3600: "\(Int(seconds / 60))m"
    case ..<86_400: "\(Int(seconds / 3600))h"
    case ..<(7 * 86_400): "\(Int(seconds / 86_400))d"
    default:
      formatted(Date.FormatStyle(timeZone: timeZone).day().month(.abbreviated).locale(locale))
    }
  }
}
