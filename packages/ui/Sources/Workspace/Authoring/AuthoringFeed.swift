import CrampetEngine
import Foundation

extension AuthoringViewState {
  /// One item of the Author screen's feed, folded from the timeline: an agent's turn, the
  /// person's decision as a note, a phase's divider, or Crampet's own work between turns.
  public struct FeedItem: Equatable, Sendable, Identifiable {
    /// The number of the first log entry it shows, stable as the feed grows.
    public let id: Int
    public let kind: FeedKind
  }

  public enum FeedKind: Equatable, Sendable {
    case marker(Phase, at: Date)
    case turn(Turn)
    case note(Note)
    /// Crampet's own steps outside an agent's turn: the draft, its verification, a warning.
    case work([Step])
  }

  /// What one agent said and did from its start until the person answered it or the phase
  /// changed.
  public struct Turn: Equatable, Sendable {
    public let role: String
    /// What its alias resolved to, when the log says.
    public let model: String?
    public internal(set) var blocks: [Block]
  }

  public enum Block: Equatable, Sendable {
    case text(String)
    /// What the Synthesiser pass changed in the draft; `isDropped` once its draft failed and
    /// the deterministic one took its place.
    case review(SynthesisReview, isDropped: Bool)
    /// `isRevision` once the person sent an earlier plan back.
    case plan(Plan, isRevision: Bool)
    /// Steps in a row, between two things the agent said.
    case steps([Step], from: Date, to: Date)
    case question(Question)
    case recording(summary: String)
  }

  public enum Step: Equatable, Sendable {
    /// `screen`: the picture of the screen it left, under the session's `artifacts/`.
    case action(Action, screen: String?)
    case stepMarked(String)
    case log(LogLevel, String)
    case draft(attempt: Int)
    case verified(attempt: Int, Verification)
  }

  /// The person's decision, as a line in the feed.
  public enum Note: Equatable, Sendable {
    case planSentBack(String)
    /// `answers` are what the person wrote to the plan's questions.
    case planApproved(steps: Int, answers: [String])
    case answered(String, confirmed: [String])
    case recordingApproved
    case recordingRejected(String)
    case saved
  }

  /// The timeline as the feed shows it:
  /// - an agent's text, steps and question group into its turn, which the person's answer or a
  ///   new phase ends;
  /// - a phase's divider shows once while the session stays in it, and none for how it ended,
  ///   which the end card says;
  /// - Crampet's steps outside a turn gather into one `work` item;
  /// - what the Synthesiser pass changed is its own turn, before the draft it made.
  public var feed: [FeedItem] {
    var builder = FeedBuilder(agents: agents)
    for entry in timeline { builder.add(entry) }
    return builder.finish()
  }
}

private struct FeedBuilder {
  typealias State = AuthoringViewState

  let agents: [State.Agent]
  private var items: [State.FeedItem] = []
  private var turn: (id: Int, value: State.Turn)?
  private var lastMarker: State.Phase?
  private var plans = 0

  init(agents: [State.Agent]) {
    self.agents = agents
  }

  mutating func add(_ entry: State.Entry) {
    switch entry.item {
    case .phase(let phase):
      guard !phase.isTerminal, phase != lastMarker else { return }
      flush()
      // A divider with nothing under it gives way to the next one.
      if case .marker = items.last?.kind { items.removeLast() }
      lastMarker = phase
      items.append(.init(id: entry.id, kind: .marker(phase, at: entry.at)))
    case .planProposed(let plan):
      flush()
      append(.plan(plan, isRevision: plans > 0), as: "planner", entry: entry)
      plans += 1
      flush()
    case .planRevisionRequested(let feedback):
      note(.planSentBack(feedback), entry)
    case .planApproved(let plan):
      note(
        .planApproved(
          steps: plan.intents.count, answers: plan.questions.compactMap(\.answer)),
        entry)
    case .agentStarted(let role, let model):
      // Each turn starts the agent again; only another agent ends the turn.
      if turn?.value.role != role {
        flush()
        turn = (entry.id, State.Turn(role: role, model: model, blocks: []))
      }
    case .said(let role, let text):
      append(.text(text), as: role, entry: entry)
    case .action(let action, let screen):
      step(.action(action, screen: screen), entry)
    case .stepMarked(let intent):
      step(.stepMarked(intent), entry)
    case .question(let question):
      append(.question(question), as: turn?.value.role ?? "operator", entry: entry)
    case .answer(let answer, let confirmed):
      note(.answered(answer, confirmed: confirmed), entry)
    case .recordingFinished(let summary):
      append(.recording(summary: summary), as: turn?.value.role ?? "operator", entry: entry)
      flush()
    case .recordingRejected(let feedback):
      note(.recordingRejected(feedback), entry)
    case .recordingApproved:
      note(.recordingApproved, entry)
    case .reviewed(let review, let isDropped):
      flush()
      append(.review(review, isDropped: isDropped), as: "synthesizer", entry: entry)
      flush()
    case .draft(let attempt):
      step(.draft(attempt: attempt), entry)
    case .verified(let attempt, let result):
      step(.verified(attempt: attempt, result), entry)
    case .log(let level, let message):
      step(.log(level, message), entry)
    case .saved:
      // The end card shows where it went.
      note(.saved, entry)
    }
  }

  mutating func finish() -> [State.FeedItem] {
    flush()
    return items
  }

  private mutating func note(_ note: State.Note, _ entry: State.Entry) {
    flush()
    items.append(.init(id: entry.id, kind: .note(note)))
  }

  private mutating func append(_ block: State.Block, as role: String, entry: State.Entry) {
    if turn?.value.role != role {
      flush()
      let model = agents.first { $0.role == role }?.model
      turn = (entry.id, State.Turn(role: role, model: model, blocks: []))
    }
    turn?.value.blocks.append(block)
  }

  /// A step goes in the turn under way, or in the `work` item after the last turn.
  private mutating func step(_ step: State.Step, _ entry: State.Entry) {
    if var current = turn {
      if case .steps(let steps, let from, _) = current.value.blocks.last {
        current.value.blocks[current.value.blocks.count - 1] = .steps(
          steps + [step], from: from, to: entry.at)
      } else {
        current.value.blocks.append(.steps([step], from: entry.at, to: entry.at))
      }
      turn = current
    } else if let last = items.last, case .work(let steps) = last.kind {
      items[items.count - 1] = .init(id: last.id, kind: .work(steps + [step]))
    } else {
      items.append(.init(id: entry.id, kind: .work([step])))
    }
  }

  private mutating func flush() {
    guard let current = turn else { return }
    turn = nil
    items.append(.init(id: current.id, kind: .turn(current.value)))
  }
}

extension [AuthoringViewState.FeedItem] {
  /// The Operator walks in turns, with the person's answers between them: each turn's number, by
  /// its item's id.
  public var operatorTurns: [Int: Int] {
    var numbers: [Int: Int] = [:]
    for item in self {
      if case .turn(let turn) = item.kind, turn.role == "operator" {
        numbers[item.id] = numbers.count + 1
      }
    }
    return numbers
  }
}
