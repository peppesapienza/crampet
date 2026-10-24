import CrampetEngine

extension Engine: ProjectInitializing, RecentProjectListing {}

extension Engine: Doctoring {
  public nonisolated func checks() -> AsyncStream<DoctorReport.Check> { doctorChecks() }
}
