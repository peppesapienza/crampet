import CrampetEngine
import CrampetFlows
import CrampetPrimitives
import Foundation

/// What the Author screen shows of an authoring session, folded from its events as
/// `crampet author` prints them: the plan, what the agents said and did, the question it waits on,
/// the recording, the draft and its verification, and the saved flow.
public struct AuthoringViewState: Equatable, Sendable {
  // Features name these through the view state.
  public typealias Phase = SessionEvent.AuthoringState
  public typealias Plan = SessionEvent.PlanRecord
  public typealias Action = SessionEvent.TraceAction
  public typealias LogLevel = SessionEvent.LogLevel

  /// The Operator's question; an answer that confirms allows `confirms`, the dangerous labels the
  /// tools refused, once each.
  public struct Question: Equatable, Sendable {
    public let text: String
    public let confirms: [String]
  }

  /// The walk the human reviews: what the Operator said it did, the steps it marked and the checks
  /// it proposes.
  public struct Recording: Equatable, Sendable {
    public let summary: String
    public let steps: [String]
    public let assertions: [String]
  }

  public struct Saved: Equatable, Sendable {
    public let flowID: FlowID
    /// Under `.crampet/flows`.
    public let path: String
  }

  /// An agent role's `claude`: the model its alias resolved to and what its turns spent.
  public struct Agent: Equatable, Sendable {
    public let role: String
    public fileprivate(set) var model: String
    public fileprivate(set) var turns = 0
    public fileprivate(set) var costUSD = 0.0
  }

  /// One line of the session's timeline.
  public enum Item: Equatable, Sendable {
    /// The session reached a phase that doesn't wait for the human.
    case phase(Phase)
    case planProposed(Plan)
    /// The human sent the plan back.
    case planRevisionRequested(String)
    case planApproved(Plan)
    case agentStarted(role: String, model: String)
    case said(role: String, text: String)
    /// `screen`: the picture of the screen it left, under the session's `artifacts/`.
    case action(Action, screen: String?)
    case stepMarked(String)
    case question(Question)
    case answer(String, confirmed: [String])
    case recordingFinished(summary: String)
    /// The human rejected the walk.
    case recordingRejected(String)
    case recordingApproved
    /// What the Synthesiser pass changed in the draft written from the walk, at the review's
    /// entry, once the draft it made is logged; `isDropped` once that draft failed its
    /// verification and the deterministic one took its place.
    case reviewed(SynthesisReview, isDropped: Bool)
    case draft(attempt: Int)
    case verified(attempt: Int, Verification)
    case saved(Saved)
    case log(LogLevel, String)
  }

  public struct Entry: Equatable, Sendable, Identifiable {
    /// The entry's number in the log.
    public let id: Int
    public let at: Date
    public let item: Item
  }

  /// `nil` until the first state change.
  public private(set) var phase: Phase?
  /// The last phase reached before the session ended: where a failure or a cancel stopped it.
  public private(set) var reachedPhase = Phase.planning
  /// Why it `failed`.
  public private(set) var error: CrampetError?
  public private(set) var intent: String?
  public private(set) var flowID: FlowID?
  public private(set) var environment: String?
  /// The plan as last proposed or edited; what the review shows and `editPlan` replaces.
  public private(set) var plan: Plan?
  public private(set) var isPlanApproved = false
  /// The question the session waits on, until answered.
  public private(set) var question: Question?
  /// The steps the current walk has marked: a rejected walk's start over.
  public private(set) var markedSteps: [String] = []
  /// Ready once the Operator finishes, until it's rejected.
  public private(set) var recording: Recording?
  public private(set) var draft: SessionEvent.FlowText?
  public private(set) var draftAttempt = 0
  /// What the Synthesiser pass changed in the draft verified now; `nil` when the pass failed, or
  /// the draft is the deterministic one after the pass's failed its verification.
  public private(set) var review: SynthesisReview?
  /// The pictures of the screen the Operator's actions left, under `artifacts/`, in order.
  public private(set) var screens: [String] = []
  /// The latest draft's latest verification run.
  public private(set) var verification: Verification?
  public private(set) var saved: Saved?
  /// In the order each started.
  public private(set) var agents: [Agent] = []
  public private(set) var timeline: [Entry] = []
  public private(set) var startedAt: Date?
  public private(set) var endedAt: Date?
  public private(set) var lastSeq = 0
  /// The draft the Synthesiser pass reviewed and its entry, until the pass's version is logged.
  private var deterministic: Reviewed?

  private struct Reviewed: Equatable, Sendable {
    let flow: SessionEvent.FlowText
    let entry: Int
    let at: Date
  }

  public init() {}

  /// The fold of `entries`, as `apply` takes them one by one.
  public init(_ entries: some Sequence<SessionEntry>) {
    for entry in entries { apply(entry) }
  }

  public var isOver: Bool { phase?.isTerminal ?? false }

  /// Where the plan is before it's approved.
  public enum PlanProgress: Equatable, Sendable {
    case drafting, revising
    case inReview(steps: Int)
  }

  /// The plan's progress until it's approved; nil once it is, or the session ended.
  public var planProgress: PlanProgress? {
    guard !isPlanApproved, !isOver else { return nil }
    switch phase {
    case nil, .planning: return plan == nil ? .drafting : .revising
    case .awaitingPlanReview: return plan.map { .inReview(steps: $0.intents.count) }
    default: return nil
    }
  }

  /// Whether the session waits for the human's reply.
  public var awaitsReply: Bool { phase?.awaitsReply ?? false }

  /// What the agents spent so far.
  public var costUSD: Double { agents.reduce(0) { $0 + $1.costUSD } }

  /// The model the session's latest agent runs on: the Operator's while it explores.
  public var currentModel: String? { agents.last?.model }

  public mutating func apply(_ entry: SessionEntry) {
    lastSeq = entry.seq
    if startedAt == nil { startedAt = entry.at }
    if case .draftReviewed(let flow) = entry.event {
      deterministic = Reviewed(flow: flow, entry: entry.seq, at: entry.at)
    }
    if let item = item(for: entry.event, at: entry.at) {
      timeline.append(Entry(id: entry.seq, at: entry.at, item: item))
    }
  }

  /// Takes in the event, and returns the line the timeline shows for it, if any.
  private mutating func item(for event: SessionEvent, at time: Date) -> Item? {
    switch event {
    case .authoringStarted(_, let intent, let flowID, let environment):
      self.intent = intent
      self.flowID = flowID
      self.environment = environment
      return nil
    case .authoringStateChanged(let state, let error):
      phase = state
      self.error = error
      if !state.isTerminal { reachedPhase = state }
      if state.isTerminal { endedAt = time }
      // A state that waits shows as its card; `planning` as the plan's line.
      return state.awaitsReply || state == .planning ? nil : .phase(state)
    case .planProposed(let plan):
      self.plan = plan
      return .planProposed(plan)
    case .planEdited(let plan):
      self.plan = plan
      return nil
    case .planRevisionRequested(let feedback):
      return .planRevisionRequested(feedback)
    case .planApproved(let plan):
      self.plan = plan
      isPlanApproved = true
      return .planApproved(plan)
    case .agentStarted(let role, let model):
      if let index = agents.firstIndex(where: { $0.role == role }) {
        agents[index].model = model
      } else {
        agents.append(Agent(role: role, model: model))
      }
      return .agentStarted(role: role, model: model)
    case .agentSaid(let role, let text):
      return .said(role: role, text: text)
    case .agentSpent(let role, let turns, let cost):
      if let index = agents.firstIndex(where: { $0.role == role }) {
        agents[index].turns += turns
        agents[index].costUSD += cost
      }
      return nil
    case .traceAction(let action):
      return .action(action, screen: nil)
    case .artifactCreated(let path) where path.hasPrefix(Self.screensFolder):
      attach(screen: path)
      return nil
    case .traceStepMarked(let intent):
      markedSteps.append(intent)
      return .stepMarked(intent)
    case .questionAsked(let text, let confirms):
      let question = Question(text: text, confirms: confirms)
      self.question = question
      return .question(question)
    case .questionAnswered(let answer, let confirmed):
      question = nil
      return .answer(answer, confirmed: confirmed)
    case .explorationFinished(let summary, let assertions):
      recording = Recording(summary: summary, steps: markedSteps, assertions: assertions)
      return .recordingFinished(summary: summary)
    case .recordingRejected(let feedback):
      recording = nil
      markedSteps = []
      return .recordingRejected(feedback)
    case .recordingApproved:
      return .recordingApproved
    case .draftSynthesized(let attempt, let flow):
      draft = flow
      draftAttempt = attempt
      verification = nil
      review = deterministic.map { SynthesisReview(from: $0.flow.text, to: flow.text) }
      if let review, let deterministic {
        timeline.append(
          Entry(
            id: deterministic.entry, at: deterministic.at,
            item: .reviewed(review, isDropped: false)))
      } else if attempt > 1 {
        dropReview()
      }
      deterministic = nil
      return .draft(attempt: attempt)
    case .draftVerified(let attempt, let run, let runs, let result):
      let verification = Verification(run: run, runs: runs, result: result)
      self.verification = verification
      return .verified(attempt: attempt, verification)
    case .flowSaved(let flowID, let path):
      let saved = Saved(flowID: flowID, path: path)
      self.saved = saved
      return .saved(saved)
    case .log(let level, let message):
      return .log(level, message)
    // `finish` is the recording's, which `explorationFinished` shows; `apply` keeps the draft
    // the pass reviewed; the rest are a run's, and the verification's evidence.
    case .traceFinished, .draftReviewed, .artifactCreated, .stateChanged, .runSelected,
      .runStarted,
      .runFlowStarted, .runStepStarted, .runStepResult, .runFlowFinished:
      return nil
    }
  }
}

extension AuthoringViewState {
  /// Where Engine keeps the pictures of the screen the Operator's actions left, under the
  /// session's `artifacts/`; no flow's evidence folder can take its name.
  static let screensFolder = SessionEvent.walkScreensFolder + "/"

  /// Marks the last review dropped: its draft failed, and the deterministic one is verified now.
  private mutating func dropReview() {
    guard
      let index = timeline.lastIndex(where: {
        if case .reviewed = $0.item { true } else { false }
      }),
      case .reviewed(let review, _) = timeline[index].item
    else { return }
    let entry = timeline[index]
    timeline[index] = Entry(
      id: entry.id, at: entry.at, item: .reviewed(review, isDropped: true))
  }

  /// Gives the latest action the picture logged after it.
  private mutating func attach(screen path: String) {
    screens.append(path)
    guard
      let index = timeline.lastIndex(where: { if case .action = $0.item { true } else { false } }),
      case .action(let action, _) = timeline[index].item
    else { return }
    let entry = timeline[index]
    timeline[index] = Entry(id: entry.id, at: entry.at, item: .action(action, screen: path))
  }
}

extension AuthoringViewState {
  /// One of a draft's verification runs: run `run` of the `runs` in a row that make it golden.
  public struct Verification: Equatable, Sendable {
    public let run: Int
    public let runs: Int
    public let result: SessionEvent.FlowRecord

    public init(run: Int, runs: Int, result: SessionEvent.FlowRecord) {
      self.run = run
      self.runs = runs
      self.result = result
    }
  }
}
