import CrampetEngine
import Observation

/// The doctor panel's state. A check builds the driver if it isn't built and sends Claude one
/// request, so it takes seconds; the checks show as they finish.
@MainActor @Observable
public final class DoctorModel {
  public typealias Item = DoctorReport.Check.Item

  /// The report once every check is in.
  public private(set) var report: DoctorReport?
  public private(set) var isChecking = false
  /// The checks that have finished, by item, in a run or after it.
  public private(set) var finished: [Item: DoctorReport.Check] = [:]

  private let doctor: any Doctoring
  /// Tells a check from an earlier run, which can still be on its way, from this run's.
  private var run = 0

  public init(doctor: some Doctoring) {
    self.doctor = doctor
  }

  /// Checks unless a report is there or a check is running: the window runs it from a task that
  /// starts again each time it appears.
  public func checkIfNeeded() async {
    guard report == nil, !isChecking else { return }
    await recheck()
  }

  public func recheck() async {
    run += 1
    let current = run
    isChecking = true
    defer { isChecking = false }
    report = nil
    finished = [:]
    let report = await doctor.doctor { check in
      // Checks finish on other threads, and `Doctoring` can't be MainActor. A task per check
      // is the way back; the run number drops one that arrives after its run is over.
      Task { @MainActor in
        guard current == self.run else { return }
        self.finished[check.item] = check
      }
    }
    // A cancelled check (the window closed) says nothing about this Mac.
    guard !Task.isCancelled else { return }
    self.report = report
    finished = Dictionary(uniqueKeysWithValues: report.checks.map { ($0.item, $0) })
  }
}
