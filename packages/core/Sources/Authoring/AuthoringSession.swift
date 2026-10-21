import CrampetFlows
import CrampetPrimitives

/// Turning one intent into a golden flow: the aggregate of the Authoring context and its state
/// machine (docs/03-domain-model.md, Authoring session; D50).
///
/// It decides, it doesn't act: Engine runs the agents, the device and the synthesizer, and feeds
/// what they return to `handle` along with the human's replies. Each input either moves the
/// session and returns the events that record it, or throws `INVALID_ARGS` and leaves the session
/// as it was. The trace isn't held here: AgentTools records it in the session's folder.
public struct AuthoringSession: Hashable, Sendable {
  public enum State: String, Hashable, Sendable, CaseIterable {
    case planning
    case awaitingPlanReview
    /// Engine builds the app, prepares the device and runs the plan's reused flows.
    case preparing
    case exploring
    case needsInput
    case awaitingReview
    case synthesizing
    case verifying
    case awaitingSave
    case done
    case failed
    case cancelled

    public var isTerminal: Bool {
      switch self {
      case .done, .failed, .cancelled: true
      case .planning, .awaitingPlanReview, .preparing, .exploring, .needsInput, .awaitingReview,
        .synthesizing, .verifying, .awaitingSave:
        false
      }
    }
  }

  /// What moves a session: the agents' and Engine's results, and the human's replies (`reply`).
  public enum Input: Hashable, Sendable {
    case planned(Plan)
    /// The human's edited plan, replacing the current one (D52).
    case editPlan(Plan)
    /// Plan again, with the human's feedback on the current plan.
    case revisePlan(feedback: String)
    case approvePlan
    /// The app is built, the device ready and the reused flows ran.
    case prepared
    case asked(question: String)
    case answer(String)
    case explored(ExplorationReport)
    /// Explore more, with the human's feedback on the recording.
    case rejectRecording(feedback: String)
    case approveRecording
    case synthesized(Flow)
    /// Every verification run passed.
    case verified
    /// A verification run failed: synthesize again while attempts remain.
    case verificationFailed(CrampetError)
    /// Engine wrote the draft to the project's flows.
    case saved(FlowID)
    /// Anything that stops the session: a budget, the device, the build, an agent.
    case fail(CrampetError)
    case cancel
  }

  public static let defaultSynthesisAttempts = 3

  public let id: SessionID
  public let projectID: ProjectID
  public let intent: String
  /// The project's flows when the session started: the ones a plan can reuse.
  public let flows: Set<FlowID>
  /// How many drafts verification may reject before the session fails.
  public let maxSynthesisAttempts: Int

  public private(set) var state: State
  public private(set) var plan: Plan?
  /// While it `needsInput`.
  public private(set) var question: String?
  /// The last exploration's, until the human rejects the recording.
  public private(set) var report: ExplorationReport?
  /// The last synthesized flow, kept when verification sends it back.
  public private(set) var draft: Flow?
  public private(set) var synthesisAttempts = 0
  /// Why it `failed`.
  public private(set) var error: CrampetError?
  /// Once it's `done`.
  public private(set) var savedFlow: FlowID?

  private init(
    id: SessionID, projectID: ProjectID, intent: String, flows: Set<FlowID>,
    maxSynthesisAttempts: Int
  ) {
    self.id = id
    self.projectID = projectID
    self.intent = intent
    self.flows = flows
    self.maxSynthesisAttempts = maxSynthesisAttempts
    self.state = .planning
  }

  /// A session for `intent`, `planning`, and the events that record its start.
  public static func start(
    id: SessionID = SessionID(), projectID: ProjectID, intent: String, flows: Set<FlowID>,
    maxSynthesisAttempts: Int = defaultSynthesisAttempts
  ) throws -> (session: AuthoringSession, events: [AuthoringEvent]) {
    try intent.requireText("An intent")
    guard maxSynthesisAttempts > 0 else {
      throw CrampetError.invalid("A session needs at least one synthesis attempt")
    }
    let session = AuthoringSession(
      id: id, projectID: projectID, intent: intent, flows: flows,
      maxSynthesisAttempts: maxSynthesisAttempts)
    return (session, [.started(intent: intent), .stateChanged(.planning)])
  }

  /// Applies `input` and returns the events it caused, the state change last. An input the
  /// current state doesn't take, or an invalid one, throws and changes nothing.
  public mutating func handle(_ input: Input) throws -> [AuthoringEvent] {
    var next = self
    let events = try next.apply(input)
    self = next
    return events
  }

  private mutating func apply(_ input: Input) throws -> [AuthoringEvent] {
    switch (state, input) {
    case (.planning, .planned(let plan)):
      try plan.checkReused(in: flows)
      self.plan = plan
      return [.planProposed(plan)] + move(to: .awaitingPlanReview)

    case (.awaitingPlanReview, .editPlan(let plan)):
      try plan.checkReused(in: flows)
      self.plan = plan
      return [.planEdited(plan)]

    case (.awaitingPlanReview, .revisePlan(let feedback)):
      try feedback.requireText("Feedback")
      return [.planRevisionRequested(feedback: feedback)] + move(to: .planning)

    case (.awaitingPlanReview, .approvePlan):
      // `planned` set it on the way in.
      guard let plan else { throw illegal(input) }
      try plan.checkApprovable()
      return [.planApproved(plan)] + move(to: .preparing)

    case (.preparing, .prepared):
      return move(to: .exploring)

    case (.exploring, .asked(let question)):
      try question.requireText("A question")
      self.question = question
      return [.questionAsked(question)] + move(to: .needsInput)

    case (.needsInput, .answer(let answer)):
      try answer.requireText("An answer")
      question = nil
      return [.questionAnswered(answer)] + move(to: .exploring)

    case (.exploring, .explored(let report)):
      self.report = report
      return [.explorationFinished(report)] + move(to: .awaitingReview)

    case (.awaitingReview, .rejectRecording(let feedback)):
      try feedback.requireText("Feedback")
      report = nil
      return [.recordingRejected(feedback: feedback)] + move(to: .exploring)

    case (.awaitingReview, .approveRecording):
      return [.recordingApproved] + move(to: .synthesizing)

    case (.synthesizing, .synthesized(let flow)):
      draft = flow
      synthesisAttempts += 1
      return [.draftSynthesized(flow, attempt: synthesisAttempts)] + move(to: .verifying)

    case (.verifying, .verified):
      return [.verificationPassed] + move(to: .awaitingSave)

    case (.verifying, .verificationFailed(let error)):
      let failed = AuthoringEvent.verificationFailed(error, attempt: synthesisAttempts)
      return if synthesisAttempts < maxSynthesisAttempts {
        [failed] + move(to: .synthesizing)
      } else {
        [failed] + fail(error)
      }

    case (.awaitingSave, .saved(let flow)):
      savedFlow = flow
      return [.flowSaved(flow)] + move(to: .done)

    case (_, .fail(let error)) where !state.isTerminal:
      return fail(error)

    case (_, .cancel) where !state.isTerminal:
      return move(to: .cancelled)

    default:
      throw illegal(input)
    }
  }

  private mutating func move(to state: State) -> [AuthoringEvent] {
    self.state = state
    return [.stateChanged(state)]
  }

  private mutating func fail(_ error: CrampetError) -> [AuthoringEvent] {
    self.error = error
    return [.failed(error)] + move(to: .failed)
  }

  private func illegal(_ input: Input) -> CrampetError {
    .invalid("Can't \(input.action) while the authoring session is \(state.rawValue)")
  }
}

extension AuthoringSession.Input {
  /// What it asks for, as an error names it: "Can't approve the plan while …".
  fileprivate var action: String {
    switch self {
    case .planned: "take a plan"
    case .editPlan: "edit the plan"
    case .revisePlan: "revise the plan"
    case .approvePlan: "approve the plan"
    case .prepared: "start exploring"
    case .asked: "ask a question"
    case .answer: "answer"
    case .explored: "finish exploring"
    case .rejectRecording: "reject the recording"
    case .approveRecording: "approve the recording"
    case .synthesized: "take a draft"
    case .verified, .verificationFailed: "take a verification"
    case .saved: "save the flow"
    case .fail: "fail"
    case .cancel: "cancel"
    }
  }
}

extension String {
  fileprivate func requireText(_ what: String) throws {
    if isBlank { throw CrampetError.invalid("\(what) can't be empty") }
  }
}
