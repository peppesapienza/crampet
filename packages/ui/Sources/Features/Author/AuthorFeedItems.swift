import CrampetAgentFeed
import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// One item of the session's feed, as the agent feed's components draw it. `live` is what's under
/// way at the feed's end, drawn in the last item when it belongs there.
struct AuthorFeedItem: View {
  let item: AuthoringViewState.FeedItem
  let state: AuthoringViewState
  /// Where each picture of a screen is, by its path; one not found yet shows as a placeholder.
  let screens: [String: URL]
  /// The Operator's turn number, which its header shows after the model.
  let turn: Int?
  let live: LiveWork?
  /// The feed's last item, whose last block the card that waits may show instead.
  let isLastItem: Bool

  var body: some View {
    switch item.kind {
    case .marker(let phase, let at):
      FeedMarker(Text(phase.markerTitle), detail: state.startedAt.map { Text(at.clock(since: $0)) })
    case .note(let note):
      UserNote(note.text)
    case .turn(let turn):
      AgentMessage(AgentIdentity(role: turn.role), detail: detail(turn)) {
        ForEach(Array(turn.blocks.enumerated()), id: \.offset) { index, block in
          let isLast = index == turn.blocks.count - 1
          BlockView(
            block: block, state: state, screens: screens,
            isRunning: isLast && live?.inTurn == true,
            awaitsCard: isLast && isLastItem && state.awaitsReply)
        }
        if let live, live.inTurn, !turn.endsInSteps {
          Trace { TraceLine(Text(live.title), systemImage: "ellipsis", status: .running) }
        }
      }
    case .work(let steps):
      AgentMessage(.crampet) {
        Trace {
          ForEach(Array(steps.enumerated()), id: \.offset) { _, step in
            StepLine(step: step, state: state)
          }
          if let live, live.inTurn {
            TraceLine(Text(live.title), systemImage: "ellipsis", status: .running)
          }
        }
      }
    }
  }
}

extension AuthorFeedItem {
  /// `sonnet-5-5 · turn 2`.
  fileprivate func detail(_ turn: AuthoringViewState.Turn) -> Text? {
    let parts = [turn.model?.shortModel, self.turn.map { "turn \($0)" }].compactMap(\.self)
    return parts.isEmpty ? nil : Text(parts.joined(separator: " · "))
  }
}

/// What's under way while nothing waits for the person, and who's doing it.
struct LiveWork {
  let agent: AgentIdentity
  let title: LocalizedStringKey
  /// Drawn inside the last item, the agent's own turn or Crampet's work, rather than as its own.
  let inTurn: Bool

  init(agent: AgentIdentity, title: LocalizedStringKey, inTurn: Bool = false) {
    self.agent = agent
    self.title = title
    self.inTurn = inTurn
  }
}

extension AuthoringViewState.Turn {
  fileprivate var endsInSteps: Bool {
    if case .steps = blocks.last { true } else { false }
  }
}

private struct BlockView: View {
  let block: AuthoringViewState.Block
  let state: AuthoringViewState
  let screens: [String: URL]
  let isRunning: Bool
  /// The card below shows this block: the plan in review, the question.
  let awaitsCard: Bool

  var body: some View {
    switch block {
    case .text(let text):
      Text(text)
    case .review(let review, let isDropped):
      SynthesisReviewView(review: review, isDropped: isDropped)
    case .question(let question):
      if !awaitsCard { Text(question.text).fontWeight(.medium) }
    case .recording(let summary):
      // The walk's card lists its steps and checks, not what the Operator said of it.
      Text(summary)
    case .plan(let plan, let isRevision):
      let title = isRevision ? Text("Revised the plan") : Text("Proposed a plan")
      let steps = Text("^[\(plan.intents.count) step](inflect: true)")
      Trace {
        if awaitsCard {
          TraceLine(title, systemImage: "list.number", detail: steps)
        } else {
          TraceDisclosure {
            TraceLine(title, systemImage: "list.number", detail: steps)
          } content: {
            VStack(alignment: .leading, spacing: Space.xxs) {
              ForEach(Array(plan.intents.enumerated()), id: \.offset) { index, intent in
                Text("\(index + 1). \(intent)").font(.callout).foregroundStyle(.inkMuted)
              }
            }
            .padding(.bottom, Space.xs)
          }
        }
      }
    case .steps(let steps, let from, let to):
      Trace {
        if steps.count < 2 && !isRunning {
          ForEach(Array(steps.enumerated()), id: \.offset) { _, step in
            StepLine(step: step, state: state)
          }
        } else {
          TraceDisclosure(isRunning: isRunning) {
            summary(steps, from: from, to: to)
          } content: {
            VStack(alignment: .leading, spacing: Space.xxs) {
              ForEach(Array(steps.enumerated()), id: \.offset) { _, step in
                StepLine(step: step, state: state)
              }
            }
          }
        }
        let pictures = steps.screens(in: screens)
        if !pictures.isEmpty { ScreenStrip(screens: pictures) }
      }
    }
  }

  /// `Worked for 9s · 4 actions · 1 blocked`, or `Working` while it runs.
  private func summary(_ steps: [AuthoringViewState.Step], from: Date, to: Date) -> some View {
    let actions = steps.compactMap { step in
      if case .action(let action, _) = step { action } else { nil }
    }
    let refused = actions.count { $0.outcome == .failed }
    let blocked = refused > 0 ? " · \(refused) blocked" : ""
    let counts = Text("^[\(actions.count) action](inflect: true)\(blocked)")
    let seconds = to.timeIntervalSince(from)
    return TraceLine(
      isRunning
        ? Text("Working")
        : seconds < 1 ? Text("Worked") : Text("Worked for \(Duration.seconds(seconds).brief)"),
      systemImage: "wrench.adjustable", detail: counts, status: isRunning ? .running : .done)
  }
}

/// One step, as a trace line; one with more to read opens to it.
private struct StepLine: View {
  let step: AuthoringViewState.Step
  let state: AuthoringViewState

  var body: some View {
    switch step {
    case .action(let action, _):
      if action.outcome == .failed, let message = action.message {
        TraceDisclosure {
          TraceLine(
            action.title, systemImage: action.systemImage, detail: action.note,
            status: action.status)
        } content: {
          TraceDetail { Text(message) }
        }
      } else {
        TraceLine(
          action.title, systemImage: action.systemImage, detail: action.note,
          status: action.status)
      }
    case .stepMarked(let intent):
      TraceLine(
        Text("Marked a step done"), systemImage: "checkmark.circle.fill", detail: Text(intent),
        tint: .pass)
    case .log(let level, let message):
      let lead = message.lead
      let line = TraceLine(
        Text(lead.title), systemImage: level.systemImage, status: level.status)
      if lead.isCut {
        TraceDisclosure {
          line
        } content: {
          TraceDetail { Text(message) }
        }
      } else {
        line
      }
    case .draft(let attempt):
      let line = TraceLine(
        Text(attempt > 1 ? "Wrote draft \(attempt)" : "Wrote the flow"), systemImage: "doc.text",
        detail: state.flowID.map { Text($0.rawValue).font(.code) })
      if attempt == state.draftAttempt, let draft = state.draft {
        TraceDisclosure {
          line
        } content: {
          TraceDetail {
            Text(YAMLSyntax.highlighted(draft.text)).frame(maxWidth: .infinity, alignment: .leading)
          }
        }
      } else {
        line
      }
    case .verified(_, let verification):
      let result = verification.result
      if result.status == .passed {
        TraceLine(
          Text("Run \(verification.run) of \(verification.runs) passed from a clean launch"),
          systemImage: "checkmark.seal.fill",
          detail: Text(Duration.milliseconds(result.durationMs).brief), tint: .pass)
      } else {
        TraceDisclosure {
          TraceLine(
            Text("Run \(verification.run) of \(verification.runs) failed from a clean launch"),
            systemImage: "xmark.seal.fill",
            detail: result.stoppedAt.map { Text("at \($0.description)") }, status: .failed)
        } content: {
          TraceDetail { Text(verification.verdict) }
        }
      }
    }
  }
}

extension AuthoringViewState.LogLevel {
  fileprivate var status: TraceStatus {
    switch self {
    case .warning: .warning
    case .error: .failed
    default: .done
    }
  }

  fileprivate var systemImage: String {
    switch self {
    case .warning: "exclamationmark.triangle"
    case .error: "xmark.octagon"
    default: "info.circle"
    }
  }
}

extension AuthoringViewState.Note {
  var text: Text {
    switch self {
    case .planSentBack(let feedback): Text("You sent the plan back: \(feedback)")
    case .planApproved(let steps, let answers):
      switch answers.count {
      case 0: Text("You approved the plan, ^[\(steps) step](inflect: true)")
      case 1: Text("You answered “\(answers[0].excerpt)” and approved the plan")
      default: Text("You answered \(answers.count) questions and approved the plan")
      }
    case .answered(let answer, let confirmed):
      confirmed.isEmpty
        ? Text("You answered: \(answer)")
        : Text("You allowed \(confirmed.map { "“\($0)”" }.joined(separator: ", ")) once")
    case .recordingApproved: Text("You approved the walk")
    case .recordingRejected(let feedback): Text("You sent the walk back: \(feedback)")
    case .saved: Text("You saved the flow")
    }
  }
}

extension Date {
  /// `01:42`: how far into the session this is.
  fileprivate func clock(since start: Date) -> String {
    let seconds = max(0, Int(timeIntervalSince(start)))
    return String(format: "%02d:%02d", seconds / 60, seconds % 60)
  }
}
