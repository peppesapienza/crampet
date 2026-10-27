import CrampetDevice
import CrampetEngine
import CrampetPrimitives
import CrampetProjects

/// What the app needs to start and stop runs. The engine conforms (`Engine+RunLauncher.swift`);
/// tests pass fakes.
public protocol RunLauncher: Sendable {
  /// Starts a run and returns its session once queued: its progress is the session's events.
  func launch(_ project: Project, _ request: RunRequest) async throws -> SessionID

  /// Returns once the session has ended `cancelled`.
  func cancel(_ session: SessionID) async

  /// The simulators a run can pick.
  func simulators() async throws -> [DeviceInfo]
}
