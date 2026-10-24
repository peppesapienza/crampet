import CrampetEngine

/// Whether this Mac has what Crampet needs. `Engine` conforms.
public protocol Doctoring: Sendable {
  /// - Parameter onCheck: Called with each check as it finishes, from any thread.
  func doctor(onCheck: @escaping @Sendable (DoctorReport.Check) -> Void) async -> DoctorReport
}
