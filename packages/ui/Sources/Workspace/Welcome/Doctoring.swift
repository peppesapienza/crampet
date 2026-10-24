import CrampetEngine

/// Whether this Mac has what Crampet needs. `Engine` conforms.
public protocol Doctoring: Sendable {
  /// The checks, each as it finishes; the stream ends with the last.
  func doctorChecks() -> AsyncStream<DoctorReport.Check>
}
