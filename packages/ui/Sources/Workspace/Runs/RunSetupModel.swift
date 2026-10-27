import CrampetDevice
import CrampetEngine
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Observation

/// What a run of the open checkout is set up with, the environment and the device the toolbar
/// picks, and the starting and stopping of runs. `crampet.yaml` pins the model a run uses when no
/// device is picked; heal stays off until healing exists (boundary 4).
@MainActor @Observable
public final class RunSetupModel {
  /// The environments `crampet.yaml` declares, sorted.
  public private(set) var environments: [String] = []
  /// `nil` runs without one (D41).
  public var environment: String?
  /// The simulators a run can pick; empty until read, or when there is none.
  public private(set) var devices: [DeviceInfo] = []
  /// `nil` runs on the model `crampet.yaml` pins.
  public var device: DeviceID?
  /// The model `crampet.yaml` pins, as the device picker names its default.
  public private(set) var pinnedModel: String?
  /// Why the devices couldn't be listed.
  public private(set) var devicesFailure: CrampetError?
  public private(set) var isStarting = false
  /// Why the last run didn't start; the view shows it and clears it.
  public var startFailure: CrampetError?

  @ObservationIgnored private let launcher: any RunLauncher
  @ObservationIgnored private var project: Project?

  public init(launcher: some RunLauncher) {
    self.launcher = launcher
  }

  /// Reads the project's environments and the simulators a run can pick. A device or environment
  /// picked for another project, or one that has gone, is dropped.
  public func open(_ project: Project) async {
    self.project = project
    environments = project.config.environments.keys.sorted()
    if let environment, !environments.contains(environment) { self.environment = nil }
    // The one a project declares is the one to run in, unless it has several to choose from.
    if environment == nil, environments.count == 1 { environment = environments.first }
    pinnedModel = project.config.device.ios?.model
    do {
      devices = try await launcher.simulators()
      devicesFailure = nil
    } catch is CancellationError {
      return
    } catch {
      devices = []
      devicesFailure = CrampetError(wrapping: error)
    }
    if let device, !devices.contains(where: { $0.id == device }) { self.device = nil }
  }

  /// The picked device's name, else the pinned model's.
  public var deviceTitle: String {
    device.flatMap { id in devices.first { $0.id == id }?.name } ?? pinnedModel ?? "Device"
  }

  /// Starts a run of `flows` (every flow when there are none) and the flows with one of `tags`, in
  /// the picked environment on the picked device.
  ///
  /// - Returns: The session, once queued; `nil` when it didn't start, as `startFailure` says.
  public func start(flows: [FlowID] = [], tags: [String] = []) async -> SessionID? {
    guard let project, !isStarting else { return nil }
    isStarting = true
    defer { isStarting = false }
    do {
      let request = RunRequest(
        flows: flows, tags: tags, environment: environment, device: device, trigger: .app)
      return try await launcher.launch(project, request)
    } catch is CancellationError {
      return nil
    } catch {
      startFailure = CrampetError(wrapping: error)
      return nil
    }
  }

  public func cancel(_ session: SessionID) async {
    await launcher.cancel(session)
  }
}
