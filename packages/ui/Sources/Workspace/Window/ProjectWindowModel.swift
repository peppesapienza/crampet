import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Observation

/// What a project window needs from Engine: opening the checkout, its flows and its sessions.
public typealias ProjectServices = ProjectOpening & FlowCatalog & SessionListing & SessionEvents
  & DeviceStreaming & RunLauncher & EvidenceReading & AgentAccess & AgentConfiguring

/// One project window's state (D60): its checkout, the project once open, the selection and the
/// inspector. Views bind to it and send it intents.
@MainActor @Observable
public final class ProjectWindowModel {
  public enum Phase: Sendable {
    case opening
    case opened(Project)
    /// A restored window whose checkout moved or no longer reads.
    case failed(CrampetError)
  }

  /// A session's page shows its run, or the files it wrote as evidence.
  public enum SessionTab: Hashable, Sendable {
    case run
    case evidence
  }

  /// An agent program's page on the Agents screen: one per program (Codex joins with #198).
  public enum AgentPage: Hashable, Sendable, CaseIterable {
    case claudeCode
  }

  public let checkout: CheckoutReference
  public private(set) var phase = Phase.opening
  public var route = Route.overview {
    didSet { followEvidence() }
  }
  /// Kept from one session to the next, as a reader comparing runs' evidence goes through them.
  public var sessionTab = SessionTab.run
  /// The evidence of the session on screen: the page lists it, the inspector previews it.
  public private(set) var evidence: EvidenceModel?
  public var isInspectorPresented = true
  /// The window opens the checkout in a task keyed by this, so a retry is cancelled with the
  /// window like the first attempt.
  public private(set) var openAttempt = 0

  /// The Flows screen's model, made when the checkout opens and kept while the window lives, so a
  /// flow's unsaved edits survive a visit to another place.
  public private(set) var flows: FlowsModel?
  public let sessions: SessionListModel
  /// The environment and device runs use, and starting them.
  public let runSetup: RunSetupModel
  /// Serves the events of the sessions the sidebar lists.
  public let sessionEvents: any SessionEvents
  /// Serves the live mirror of the sessions the sidebar lists.
  public let devices: any DeviceStreaming
  private let evidenceReader: any EvidenceReading
  /// The Agents screen's sign-in, which is this Mac's rather than the project's (ADR-0017).
  public let agents: AgentSignInModel
  /// The program the Agents screen shows, kept like an opened flow while the window lives.
  public var agentPage: AgentPage?
  /// Why the last change to a role's agent or model wasn't saved; the user dismisses it.
  public var agentRoleFailure: CrampetError?

  /// The sessions this window started: the only ones this process can stop.
  private var startedHere: Set<SessionID> = []

  private let projects: any ProjectOpening
  private let catalog: any FlowCatalog
  private let agentConfiguration: any AgentConfiguring
  private var agentSave: Task<Void, Never>?

  public init(checkout: CheckoutReference, services: some ProjectServices) {
    self.checkout = checkout
    projects = services
    catalog = services
    sessions = SessionListModel(listing: services)
    runSetup = RunSetupModel(launcher: services)
    sessionEvents = services
    devices = services
    evidenceReader = services
    agents = AgentSignInModel(access: services)
    agentConfiguration = services
  }

  /// A new session's page starts with its own evidence; other places have none.
  private func followEvidence() {
    guard case .session(let id) = route else {
      evidence = nil
      return
    }
    if evidence?.session != id { evidence = EvidenceModel(session: id, reader: evidenceReader) }
  }

  public var project: Project? {
    guard case .opened(let project) = phase else { return nil }
    return project
  }

  /// Opens the checkout again on every window, restored ones included: opening is cheap and reads
  /// `crampet.yaml` as it is now.
  public func open() async {
    phase = .opening
    flows = nil
    do {
      let project = try await projects.openProject(at: checkout.folder)
      let flows = FlowsModel(project: project, catalog: catalog)
      self.flows = flows
      phase = .opened(project)
      // For the sidebar's count, the flows; the Flows screen reads them again when it shows. The
      // three share nothing, and the simulator list behind `runSetup` takes a process.
      async let listed: Void = sessions.open(project)
      async let setUp: Void = runSetup.open(project)
      async let loaded: Void = flows.load()
      _ = await (listed, setUp, loaded)
    } catch is CancellationError {
      return
    } catch {
      phase = .failed(CrampetError(wrapping: error))
    }
  }

  /// Makes `role` run on `program` with `model` (`nil`: the defaults) in the project's
  /// `crampet.yaml`, and keeps the config that was written. Saves run one after another, each
  /// reading the file the last one wrote, so two quick changes both land.
  public func setAgent(
    _ role: ProjectConfig.AgentRole, program: ProjectConfig.AgentProgram?, model: String?
  ) async {
    // A task of its own so the next save can wait for this one, whoever started it.
    let previous = agentSave
    let save = Task {
      await previous?.value
      guard let project else { return }
      do {
        phase = .opened(
          try await agentConfiguration.setAgent(role, program: program, model: model, in: project))
      } catch is CancellationError {
      } catch {
        agentRoleFailure = CrampetError(wrapping: error)
      }
    }
    agentSave = save
    await save.value
  }

  public func retry() {
    openAttempt += 1
  }

  /// Starts a run of `flows` (every flow when there are none) and shows its session.
  public func startRun(flows: [FlowID] = [], tags: [String] = []) async {
    guard let id = await runSetup.start(flows: flows, tags: tags) else { return }
    startedHere.insert(id)
    route = .session(id)
    await sessions.refresh()
  }

  /// Whether the session on screen is one of this window's runs, which `cancelRun` can stop.
  public var canCancel: Bool {
    guard case .session(let id) = route else { return false }
    return startedHere.contains(id)
  }

  /// Stops the session on screen, if it is one of this window's runs.
  public func cancelRun() async {
    guard case .session(let id) = route, startedHere.contains(id) else { return }
    await runSetup.cancel(id)
    await sessions.refresh()
  }

  public func toggleInspector() {
    isInspectorPresented.toggle()
  }
}
