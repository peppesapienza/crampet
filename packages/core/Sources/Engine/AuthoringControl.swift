import CrampetAgentTools
import CrampetAuthoring
import CrampetFlows
import CrampetPrimitives

/// A running authoring session's `AuthoringSession` and both sides that move it: the pipeline
/// feeds in what the agents and the device returned (`apply`, `asked`), and `Engine.reply` the
/// human's replies (`reply`). Every input is logged before the call returns, so a reply that
/// returned is in the log, and one that threw (`INVALID_ARGS`) changed nothing.
///
/// The pipeline waits for the human with `waitForReply`: a reply wakes it, and it reads what to
/// do from the session's state, so a reply that came before it waited is never lost or taken
/// twice. What a reply hands the agents (a revision, an answer, feedback) waits here until the
/// pipeline takes it.
actor AuthoringControl {
  let log: LiveSession
  let flowID: FlowID
  let environment: String?
  private(set) var session: AuthoringSession
  /// Wakes the pipeline once per reply; a wake-up that finds nothing new is harmless.
  private let wakeUps: AsyncStream<Void>.Continuation
  nonisolated let replies: AsyncStream<Void>
  /// Writes the draft to the project's flows and returns its path under `.crampet/flows`.
  private let save: @Sendable (Flow) async throws -> String
  /// The save under way, which `end` waits for: a flow on disk is a saved session.
  private var saving: Task<Void, any Error>?

  private var revision: PlanRequest.Revision?
  private var turn: ExplorationTurn?
  /// The session's tools' guard, once exploring: what a confirming answer allows.
  private var dangerous: DangerousLabels?
  /// The labels the last question asks the human to confirm.
  private var confirmable: [String] = []

  init(
    log: LiveSession, session: AuthoringSession, flowID: FlowID, environment: String?,
    save: @escaping @Sendable (Flow) async throws -> String
  ) {
    self.log = log
    self.session = session
    self.flowID = flowID
    self.environment = environment
    self.save = save
    (replies, wakeUps) = AsyncStream.makeStream(bufferingPolicy: .bufferingNewest(1))
  }

  /// Logs the session's first events, those `AuthoringSession.start` returned.
  func started(_ events: [AuthoringEvent]) async throws {
    try await record(events)
  }

  // MARK: The pipeline's side

  /// Applies an agent's or Engine's result.
  ///
  /// - Throws: `INVALID_ARGS` when the session refuses it (a plan reusing a flow the project
  ///   lacks), `STORAGE_FAILED` when the log can't be written.
  func apply(_ input: AuthoringSession.Input) async throws {
    try await record(session.handle(input))
  }

  /// The Operator asked `question`; the dangerous labels its tools refused in the turn are what
  /// the answer may allow.
  func asked(_ question: String) async throws {
    let events = try session.handle(.asked(question: question))
    confirmable = dangerous?.takeRefused() ?? []
    try await record(events)
  }

  /// Exploration starts on `plan`, the Operator's first turn, with `dangerous` its tools' guard.
  func exploring(with dangerous: DangerousLabels, from plan: Plan) {
    self.dangerous = dangerous
    turn = .start(plan)
  }

  /// The plan the human sent back and why, once.
  func takeRevision() -> PlanRequest.Revision? {
    defer { revision = nil }
    return revision
  }

  /// The Operator's next turn, once: the first, then from the human's answer or feedback.
  func takeTurn() -> ExplorationTurn? {
    defer { turn = nil }
    return turn
  }

  /// Ends a session that hasn't ended: `cancelled`, or `failed` with `error`.
  func end(_ error: CrampetError?) async throws {
    wakeUps.finish()
    _ = try? await saving?.value
    guard !session.state.isTerminal else { return }
    try await record(session.handle(error.map { .fail($0) } ?? .cancel))
  }

  // MARK: The human's side

  /// - Throws: `INVALID_ARGS` for a reply the session's state doesn't take, an invalid plan, a
  ///   confirmation with nothing to confirm or a save already under way; what saving throws
  ///   (`FLOW_INVALID`), which leaves the session waiting to save; `STORAGE_FAILED`.
  func reply(_ reply: AuthoringReply) async throws {
    let input: AuthoringSession.Input
    var confirmed: [String] = []
    switch reply {
    case .editPlan(let plan): input = .editPlan(try plan.plan())
    case .revisePlan(let feedback): input = .revisePlan(feedback: feedback)
    case .approvePlan: input = .approvePlan
    case .answer(let answer, let confirming):
      if confirming {
        guard !confirmable.isEmpty, session.state == .needsInput else {
          throw CrampetError(
            code: .invalidArguments, message: "The question asks to confirm nothing",
            hint: "Answer it without confirming")
        }
        confirmed = confirmable
      }
      input = .answer(answer)
    case .rejectRecording(let feedback): input = .rejectRecording(feedback: feedback)
    case .approveRecording: input = .approveRecording
    case .save:
      try await saveDraft()
      wakeUps.yield()
      return
    }
    // Checked before anything below changes, so a refused reply leaves no trace.
    let before = session
    let events = try session.handle(input)
    switch input {
    case .revisePlan(let feedback):
      // `planned` set it before review.
      if let plan = before.plan { revision = PlanRequest.Revision(plan: plan, feedback: feedback) }
    case .answer(let answer):
      turn = .answer(answer)
      for label in confirmed { dangerous?.confirm(label) }
      confirmable = []
    case .rejectRecording(let feedback): turn = .feedback(feedback)
    default: break
    }
    try await record(events, confirmed: confirmed)
    wakeUps.yield()
  }

  /// Writes the draft and logs it saved, refusing a second save while one is under way: `save`
  /// suspends, and the actor would take the next reply meanwhile.
  private func saveDraft() async throws {
    guard session.state == .awaitingSave, let draft = session.draft, saving == nil else {
      throw CrampetError(
        code: .invalidArguments,
        message: "Can't save the flow while the authoring session is \(session.state.rawValue)")
    }
    // Unstructured so a cancel can't come between the write and the state that says so: `end`
    // waits for it, and cancelling the reply's task (Ctrl-C) doesn't stop it halfway.
    let task = Task {
      let path = try await save(draft)
      try await record(session.handle(.saved(draft.id)), savedPath: path)
    }
    saving = task
    defer { saving = nil }
    try await task.value
  }

  // MARK: The log

  /// Logs `events` in the log's types; `failed` rides on the state change that follows it.
  private func record(
    _ events: [AuthoringEvent], confirmed: [String] = [], savedPath: String = ""
  ) async throws {
    var failure: CrampetError?
    for event in events {
      let logged: SessionEvent?
      switch event {
      case .questionAsked(let question):
        logged = .questionAsked(question: question, confirms: confirmable)
      case .questionAnswered(let answer):
        logged = .questionAnswered(answer: answer, confirmed: confirmed)
      case .flowSaved(let id):
        logged = .flowSaved(flowID: id, path: savedPath)
      case .failed(let error):
        failure = error
        logged = nil
      case .stateChanged(.failed):
        logged = .authoringStateChanged(state: .failed, error: failure)
      default:
        logged = SessionEvent(
          event, flowID: flowID, projectID: session.projectID, environment: environment)
      }
      if let logged { try await log.record(logged) }
      // Warnings, not refusals: the human decides at the save (O9).
      if case .draftSynthesized(let flow, _) = event {
        for warning in flow.coverageWarnings {
          try await log.record(.log(level: .warning, message: "The draft: \(warning)"))
        }
      }
    }
  }
}
