import CrampetEngine
import Observation

/// The doctor panel's state. A check builds the driver if it isn't built and sends Claude one
/// request, so it takes seconds and the panel shows it running.
@MainActor @Observable
public final class DoctorModel {
  public enum Phase: Sendable, Equatable {
    case idle
    case checking
    case checked(DoctorReport)
  }

  public private(set) var phase = Phase.idle

  private let doctor: any Doctoring

  public init(doctor: some Doctoring) {
    self.doctor = doctor
  }

  public var report: DoctorReport? {
    guard case .checked(let report) = phase else { return nil }
    return report
  }

  /// Checks once, until `recheck()`: the window runs it from a task that starts again each time
  /// it appears.
  public func checkIfNeeded() async {
    guard case .idle = phase else { return }
    await recheck()
  }

  public func recheck() async {
    phase = .checking
    let report = await doctor.doctor()
    // A cancelled check (the window closed) says nothing about this Mac.
    guard !Task.isCancelled else {
      phase = .idle
      return
    }
    phase = .checked(report)
  }
}
