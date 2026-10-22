import CrampetEngine

/// Whether this Mac has what Crampet needs. `Engine` conforms.
public protocol Doctoring: Sendable {
  func doctor() async -> DoctorReport
}
