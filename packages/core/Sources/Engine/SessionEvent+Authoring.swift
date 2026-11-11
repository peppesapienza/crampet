import CrampetAuthoring
import CrampetDevice
import CrampetFlows
import CrampetPrimitives

// The payloads of an authoring session's events, in the log's own types (D46): Authoring's
// `Plan` and `AuthoringSession.State` and Device's trace can change without changing the format.

extension SessionEvent {
  /// Where an authoring session is (docs/03-domain-model.md, Authoring session).
  public enum AuthoringState: String, Codable, Sendable, Hashable, CaseIterable {
    case planning
    case awaitingPlanReview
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

    /// Whether the session waits for the human's `reply`.
    public var awaitsReply: Bool {
      switch self {
      case .awaitingPlanReview, .needsInput, .awaitingReview, .awaitingSave: true
      case .planning, .preparing, .exploring, .synthesizing, .verifying, .done, .failed,
        .cancelled:
        false
      }
    }
  }

  /// A plan as the Planner proposed it or the human edited it: what `reply(.editPlan)` takes back.
  public struct PlanRecord: Codable, Sendable, Hashable {
    public struct Question: Codable, Sendable, Hashable {
      public let text: String
      public let answer: String?

      public init(text: String, answer: String? = nil) {
        self.text = text
        self.answer = answer
      }
    }

    public let intents: [String]
    public let reusedFlows: [FlowID]
    public let vars: [String]
    public let secrets: [String]
    public let questions: [Question]

    public init(
      intents: [String], reusedFlows: [FlowID] = [], vars: [String] = [], secrets: [String] = [],
      questions: [Question] = []
    ) {
      self.intents = intents
      self.reusedFlows = reusedFlows
      self.vars = vars
      self.secrets = secrets
      self.questions = questions
    }

    /// This plan with `answers` given to its questions, by question text.
    public func answering(_ answers: [String: String]) -> PlanRecord {
      PlanRecord(
        intents: intents, reusedFlows: reusedFlows, vars: vars, secrets: secrets,
        questions: questions.map { Question(text: $0.text, answer: answers[$0.text] ?? $0.answer) })
    }

    init(_ plan: Plan) {
      self.init(
        intents: plan.intents, reusedFlows: plan.reusedFlows, vars: plan.vars,
        secrets: plan.secrets,
        questions: plan.openQuestions.map { Question(text: $0.text, answer: $0.answer) })
    }

    func redacting(_ redaction: SecretRedaction) -> PlanRecord {
      PlanRecord(
        intents: intents.map(redaction.redacting), reusedFlows: reusedFlows, vars: vars,
        secrets: secrets,
        questions: questions.map {
          Question(text: redaction.redacting($0.text), answer: $0.answer.map(redaction.redacting))
        })
    }
  }

  /// A traced device tool call, summarised: the tool, what it acted on and how it went.
  public struct TraceAction: Codable, Sendable, Hashable {
    public enum Outcome: String, Codable, Sendable, Hashable {
      case changed, unchanged, timedOut, failed
    }

    public let tool: String
    /// The element, as `button “Continue”` or `#home.next`, if the call had one.
    public let target: String?
    /// What it typed (never a secret's value: `fill_secret` shows the name), the direction, the
    /// alert's answer.
    public let detail: String?
    public let outcome: Outcome
    /// Why it `failed`.
    public let message: String?

    public init(
      tool: String, target: String? = nil, detail: String? = nil, outcome: Outcome,
      message: String? = nil
    ) {
      self.tool = tool
      self.target = target
      self.detail = detail
      self.outcome = outcome
      self.message = message
    }

    func redacting(_ redaction: SecretRedaction) -> TraceAction {
      TraceAction(
        tool: tool, target: target.map(redaction.redacting),
        detail: detail.map(redaction.redacting), outcome: outcome,
        message: message.map(redaction.redacting))
    }
  }
}

extension SessionEvent.PlanRecord {
  /// The edited plan, refused (`INVALID_ARGS`) when it breaks `Plan`'s invariants.
  func plan() throws -> Plan {
    try Plan(
      intents: intents, reusedFlows: reusedFlows, vars: vars, secrets: secrets,
      openQuestions: questions.map { Plan.Question($0.text, answer: $0.answer) })
  }
}

extension SessionEvent {
  /// What an `AuthoringEvent` is in the log; `nil` for those the pipeline logs itself with more
  /// (a verification's result) or that a state change already says.
  init?(_ event: AuthoringEvent, flowID: FlowID, projectID: ProjectID, environment: String?) {
    switch event {
    case .started(let intent):
      self = .authoringStarted(
        projectID: projectID, intent: intent, flowID: flowID, environment: environment)
    case .stateChanged(let state):
      self = .authoringStateChanged(state: AuthoringState(state), error: nil)
    case .planProposed(let plan): self = .planProposed(plan: PlanRecord(plan))
    case .planEdited(let plan): self = .planEdited(plan: PlanRecord(plan))
    case .planRevisionRequested(let feedback): self = .planRevisionRequested(feedback: feedback)
    case .planApproved(let plan): self = .planApproved(plan: PlanRecord(plan))
    case .explorationFinished(let report):
      self = .explorationFinished(
        summary: report.summary, assertions: report.proposedAssertions)
    case .recordingRejected(let feedback): self = .recordingRejected(feedback: feedback)
    case .recordingApproved: self = .recordingApproved
    case .draftSynthesized(let flow, let attempt):
      self = .draftSynthesized(attempt: attempt, flow: FlowText(flow))
    // The pipeline logs these with what only it knows: the labels a question asks to confirm,
    // the verification's result, the saved file's path; `failed` rides on the state change.
    case .questionAsked, .questionAnswered, .verificationPassed, .verificationFailed, .flowSaved,
      .failed:
      return nil
    }
  }

  /// A trace entry as the log shows it; `nil` for the notes and the human's words, which the log
  /// has as questions, answers and feedback.
  init?(_ entry: InteractionTrace.Entry) {
    switch entry {
    case .action(let action): self = .traceAction(action: TraceAction(action))
    case .stepBoundary(_, let intent): self = .traceStepMarked(intent: intent)
    case .finish(let finish):
      self = .traceFinished(summary: finish.summary, assertions: finish.assertions.map(\.intent))
    case .note, .user: return nil
    }
  }
}

extension SessionEvent.AuthoringState {
  init(_ state: AuthoringSession.State) {
    self =
      switch state {
      case .planning: .planning
      case .awaitingPlanReview: .awaitingPlanReview
      case .preparing: .preparing
      case .exploring: .exploring
      case .needsInput: .needsInput
      case .awaitingReview: .awaitingReview
      case .synthesizing: .synthesizing
      case .verifying: .verifying
      case .awaitingSave: .awaitingSave
      case .done: .done
      case .failed: .failed
      case .cancelled: .cancelled
      }
  }
}

extension SessionEvent.TraceAction {
  init(_ action: InteractionTrace.Action) {
    let detail: String? =
      switch action.kind {
      case .fill(let text): "“\(text)”"
      case .fillSecret(let name): "${secrets.\(name)}"
      case .scroll(let direction), .swipe(let direction): "\(direction)"
      case .handleAlert(.accept): "accept"
      case .handleAlert(.dismiss): "dismiss"
      case .handleAlert(.tap(let button)): "tap “\(button)”"
      case .waitFor(let state, let text, _):
        text.map { "\(state.rawValue) “\($0)”" } ?? state.rawValue
      case .relaunch(let clearState): clearState ? "clear state" : nil
      case .tap, .longPress, .back, .hideKeyboard: nil
      }
    let (outcome, message): (Outcome, String?) =
      switch action.outcome {
      case .changed: (.changed, nil)
      case .unchanged: (.unchanged, nil)
      case .timedOut: (.timedOut, nil)
      case .failed(let message): (.failed, message)
      }
    self.init(
      tool: action.kind.tool, target: action.target.map(\.fingerprint.shown), detail: detail,
      outcome: outcome, message: message)
  }
}

extension ElementFingerprint {
  /// `#home.next`, else `button “Continue”`, else the role.
  fileprivate var shown: String {
    if let identifier { return "#\(identifier)" }
    if let words = label ?? text { return "\(role.rawValue) “\(words)”" }
    return role.rawValue
  }
}
