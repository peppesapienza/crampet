import CrampetDevice
import CrampetEngine
import CrampetPrimitives
import CrampetProjects
import Foundation
import Observation

/// The Author screen's session (#41): the start form, then one authoring session followed from
/// its events and answered through `reply`, as `crampet author` answers it. The window keeps it,
/// so the session goes on while another place is on screen.
@MainActor @Observable
public final class AuthoringModel {
  /// The journey, in words, as the start form holds it.
  public var intent = ""
  /// `nil` authors without one (D41).
  public var environment: String?
  /// The environments `crampet.yaml` declares, sorted.
  public private(set) var environments: [String] = []
  /// The session this model started, or replays.
  public private(set) var session: SessionID?
  public private(set) var state = AuthoringViewState()
  public private(set) var isStarting = false
  /// A reply is on its way: the controls that send one wait for it.
  public private(set) var isReplying = false
  /// Why the session didn't start, or a reply was refused; the view shows it and clears it.
  public var failure: CrampetError?
  /// Why following the session's events stopped before its end.
  public private(set) var streamFailure: CrampetError?
  /// Where each of the state's `screens` is, once its file is found.
  public private(set) var screens: [String: URL] = [:]

  @ObservationIgnored private let control: any AuthoringSessions
  @ObservationIgnored private let sessions: any SessionEvents
  /// Finds the screens' files; without it, they show as placeholders.
  @ObservationIgnored private let evidence: (any EvidenceReading)?
  @ObservationIgnored private var project: Project?

  public init(
    control: some AuthoringSessions, sessions: some SessionEvents,
    evidence: (any EvidenceReading)? = nil
  ) {
    self.control = control
    self.sessions = sessions
    self.evidence = evidence
  }

  /// Reads the project's environments, keeping the picked one if it's still declared.
  public func open(_ project: Project) {
    self.project = project
    environments = project.config.environments.keys.sorted()
    if let environment, !environments.contains(environment) { self.environment = nil }
    if environment == nil, environments.count == 1 { environment = environments.first }
  }

  public var canStart: Bool {
    project != nil && session == nil && !isStarting
      && !intent.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
  }

  /// Starts authoring the form's intent in the picked environment, on `device` (`nil`: the model
  /// `crampet.yaml` pins).
  public func start(device: DeviceID?) async {
    guard let project, canStart else { return }
    isStarting = true
    defer { isStarting = false }
    let request = AuthoringRequest(
      intent: intent.trimmingCharacters(in: .whitespacesAndNewlines), environment: environment,
      device: device)
    do {
      let id = try await control.startAuthoringSession(project, request)
      session = id
      state = AuthoringViewState()
      screens = [:]
      streamFailure = nil
    } catch is CancellationError {
    } catch {
      failure = CrampetError(wrapping: error)
    }
  }

  /// Applies the session's entries until it ends, the stream fails or the caller is cancelled;
  /// following it again resumes after the last entry applied.
  public func follow() async {
    guard let session else { return }
    streamFailure = nil
    do {
      try await sessions.follow(session, from: state.lastSeq + 1) { entries in
        // A later session may have replaced this one while its entries were read.
        guard self.session == session else { return }
        var next = state
        for entry in entries { next.apply(entry) }
        state = next
      }
    } catch is CancellationError {
    } catch {
      streamFailure = CrampetError(wrapping: error)
    }
  }

  /// Whether a screen the state has isn't found yet.
  public var isMissingScreens: Bool { state.screens.contains { screens[$0] == nil } }

  /// Reads the session's files again when the state has a screen not found yet: a screen's file
  /// is written before it's logged.
  public func findScreens() async {
    guard let session, let evidence, isMissingScreens else { return }
    // A screen not found shows as a placeholder until a later read finds it.
    guard let files = try? await evidence.evidence(of: session).files,
      self.session == session
    else { return }
    let wanted = Set(state.screens)
    for file in files where wanted.contains(file.path) { screens[file.path] = file.url }
  }

  /// Sends `reply`; a refusal leaves the session as it was and shows as `failure`.
  public func reply(_ reply: AuthoringReply) async {
    guard let session, !isReplying else { return }
    isReplying = true
    defer { isReplying = false }
    do {
      try await control.reply(session, reply)
    } catch is CancellationError {
    } catch {
      failure = CrampetError(wrapping: error)
    }
  }

  /// Approves `plan`, sending it first as the human's edit when it isn't the session's (D52): its
  /// questions answered, its steps rewritten.
  public func approve(_ plan: AuthoringViewState.Plan) async {
    guard let session, !isReplying else { return }
    isReplying = true
    defer { isReplying = false }
    do {
      if plan != state.plan { try await control.reply(session, .editPlan(plan)) }
      try await control.reply(session, .approvePlan)
    } catch is CancellationError {
    } catch {
      failure = CrampetError(wrapping: error)
    }
  }

  /// Whether `cancel` can stop the session: one this model started that hasn't ended.
  public var canCancel: Bool { session != nil && !state.isOver }

  public func cancel() async {
    guard let session, canCancel else { return }
    await control.cancel(session)
  }

  /// Clears an ended session for the next one, keeping the environment.
  public func reset() {
    guard state.isOver || session == nil else { return }
    session = nil
    state = AuthoringViewState()
    screens = [:]
    streamFailure = nil
    failure = nil
    intent = ""
  }
}

#if DEBUG
  extension AuthoringModel {
    /// The recorded session `fixture` (`packages/ui/Fixtures/sessions/`), replayed to its end or
    /// through the entry that first reaches `phase`, for previews.
    public static func preview(
      _ fixture: String, through phase: AuthoringViewState.Phase? = nil
    ) -> AuthoringModel {
      let folder = SessionReplay.fixtureFolder(fixture)
      // What follows the prefix stays unread: the preview stops where it's asked to.
      let model = AuthoringModel(control: PreviewAuthoring(), sessions: NoMoreEvents())
      let entries = (try? Engine.recordedEvents(inSession: folder)) ?? []
      let end =
        phase.flatMap { phase in
          entries.firstIndex { entry in
            if case .authoringStateChanged(phase, _) = entry.event { true } else { false }
          }
        } ?? entries.count - 1
      model.session = SessionID()
      model.state = AuthoringViewState(entries.prefix(end + 1))
      model.intent = model.state.intent ?? ""
      for path in model.state.screens {
        model.screens[path] = folder.appending(path: "artifacts/\(path)")
      }
      return model
    }
  }

  private struct NoMoreEvents: SessionEvents {
    func events(_ session: SessionID, from seq: Int) async
      -> AsyncThrowingStream<SessionEntry, any Error>
    { AsyncThrowingStream { $0.finish() } }
  }

  /// Takes every reply and starts nothing, for previews.
  public struct PreviewAuthoring: AuthoringSessions {
    public init() {}

    public func startAuthoringSession(_ project: Project, _ request: AuthoringRequest) async throws
      -> SessionID
    { SessionID() }

    public func reply(_ session: SessionID, _ reply: AuthoringReply) async throws {}
    public func cancel(_ session: SessionID) async {}
  }
#endif
