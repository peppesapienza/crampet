import CrampetEngine
import Observation

/// The doctor panel's state. A check builds the driver if it isn't built and sends Claude one
/// request, so it takes seconds and the panel shows it running.
@MainActor @Observable
public final class DoctorModel {
  public private(set) var report: DoctorReport?
  public private(set) var isChecking = false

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
    let report = await doctor.doctor()
    // A cancelled check (the window closed) says nothing about this Mac.
    guard !Task.isCancelled else { return }
    self.report = report
  }
}
