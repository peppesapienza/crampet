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
    isChecking = true
    defer { isChecking = false }
    report = nil
    finished = [:]
    for await check in doctor.doctorChecks() {
      finished[check.item] = check
    }
    // A cancelled check (the window closed) says nothing about this Mac.
    guard !Task.isCancelled else { return }
    report = DoctorReport(unordered: finished.values)
  }
}
