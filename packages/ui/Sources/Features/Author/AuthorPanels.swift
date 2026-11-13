import CrampetDesignSystem
import CrampetFlows
import CrampetWorkspace
import SwiftUI

/// The plan: the flows it runs first, its steps, the values it needs and its questions. In review
/// the steps and answers can be edited, and approving sends the edit first (`editPlan`, D52);
/// sending it back with words asks the Planner again (`revisePlan`).
struct PlanPanel: View {
  let plan: AuthoringViewState.Plan
  let isReviewing: Bool
  let isApproved: Bool
  let isBusy: Bool
  let approve: (AuthoringViewState.Plan) -> Void
  let revise: (String) -> Void

  /// The steps as edited, each with an identity of its own so editing one keeps its field.
  @State private var steps: [EditedStep] = []
  @State private var answers: [String: String] = [:]
  @State private var feedback = ""
  /// Once approved, the plan shrinks to its steps: the thread below it is what's live.
  @State private var showsDetails = false

  struct EditedStep: Identifiable, Equatable {
    let id = UUID()
    var text: String
  }

  var body: some View {
    Panel(Text("\(Image(systemName: "list.number")) Plan")) {
      if isApproved {
        if hasDetails {
          Button(showsDetails ? "Approved · Hide Details" : "Approved · Show Details") {
            showsDetails.toggle()
          }
          .buttonStyle(.plain)
          .help("The flows it runs first, the values it needs and the answers")
        } else {
          Text("Approved")
        }
      } else if isReviewing {
        Text("Waiting for you")
      }
    } content: {
      VStack(alignment: .leading, spacing: Space.md) {
        if !isApproved || showsDetails { details }
        stepList
        if !isApproved || showsDetails {
          if !plan.questions.isEmpty { questions }
        }
        if isReviewing {
          ReviewControls(
            placeholder: "What to change", feedback: $feedback, isBusy: isBusy,
            sendBack: "Send Back",
            sendBackHelp: "Ask the Planner for another plan, with what to change",
            approveHelp: canApprove ? "Walk this plan on the device" : "Answer the questions first",
            canApprove: canApprove, sendBackAction: revise, approve: { approve(edited) })
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(Space.lg)
    }
    .onAppear { reset() }
    .onChange(of: plan) { reset() }
  }

  private var hasDetails: Bool {
    !plan.reusedFlows.isEmpty || !plan.vars.isEmpty || !plan.secrets.isEmpty
      || !plan.questions.isEmpty
  }

  @ViewBuilder private var details: some View {
    if !plan.reusedFlows.isEmpty {
      HStack(spacing: Space.sm) {
        Text("First runs").foregroundStyle(.inkSubtle)
        ForEach(plan.reusedFlows, id: \.self) { flow in
          StatusBadge(flow.rawValue, tone: .neutral)
        }
      }
      .font(.callout)
    }
    names("Variables", plan.vars)
    names("Secrets", plan.secrets)
  }

  @ViewBuilder private var stepList: some View {
    VStack(alignment: .leading, spacing: Space.sm) {
      ForEach(Array(steps.enumerated()), id: \.element.id) { index, step in
        HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
          Text("\(index + 1).")
            .monospacedDigit()
            .foregroundStyle(.inkSubtle)
            .frame(minWidth: Space.lg, alignment: .trailing)
          if isReviewing {
            TextField("What the step does", text: $steps[index].text, axis: .vertical)
              .textFieldStyle(.crampet)
            Button("Move Up", systemImage: "arrow.up") { move(index, by: -1) }
              .disabled(index == 0)
            Button("Remove Step", systemImage: "minus.circle") { steps.remove(at: index) }
              .disabled(steps.count == 1)
          } else {
            Text(step.text).foregroundStyle(.ink).textSelection(.enabled)
          }
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.crampet(.ghost, iconOnly: true))
      }
      if isReviewing {
        Button("Add Step", systemImage: "plus") { steps.append(EditedStep(text: "")) }
          .buttonStyle(.crampet(.ghost))
      }
    }
  }

  @ViewBuilder private func names(_ title: LocalizedStringKey, _ names: [String]) -> some View {
    if !names.isEmpty {
      HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
        Text(title).foregroundStyle(.inkSubtle)
        Text(names.joined(separator: ", ")).font(.code).foregroundStyle(.inkMuted)
      }
      .font(.callout)
    }
  }

  private var questions: some View {
    VStack(alignment: .leading, spacing: Space.sm) {
      SectionLabel("Questions")
      ForEach(plan.questions, id: \.text) { question in
        VStack(alignment: .leading, spacing: Space.xs) {
          Text(question.text).foregroundStyle(.ink)
          if isReviewing {
            TextField("Your answer", text: answer(to: question.text))
              .textFieldStyle(.crampet)
          } else {
            Label {
              Text(question.answer ?? "Unanswered").foregroundStyle(.inkMuted)
            } icon: {
              Image(systemName: "arrow.turn.down.right").foregroundStyle(.inkSubtle)
            }
          }
        }
      }
    }
  }

  private var edited: AuthoringViewState.Plan {
    let answered = plan.answering(
      answers.compactMapValues { trimmed($0).isEmpty ? nil : trimmed($0) })
    return AuthoringViewState.Plan(
      intents: steps.map { trimmed($0.text) }.filter { !$0.isEmpty },
      reusedFlows: plan.reusedFlows, vars: plan.vars, secrets: plan.secrets,
      questions: answered.questions)
  }

  /// The session refuses an approval with a question unanswered, or with no steps.
  private var canApprove: Bool {
    let plan = edited
    return !plan.intents.isEmpty && plan.questions.allSatisfy { $0.answer != nil }
  }

  private func answer(to question: String) -> Binding<String> {
    Binding(get: { answers[question] ?? "" }, set: { answers[question] = $0 })
  }

  private func move(_ index: Int, by offset: Int) {
    let target = index + offset
    guard steps.indices.contains(target) else { return }
    steps.swapAt(index, target)
  }

  private func reset() {
    steps = plan.intents.map { EditedStep(text: $0) }
    answers = Dictionary(
      plan.questions.compactMap { question in question.answer.map { (question.text, $0) } },
      uniquingKeysWith: { first, _ in first })
  }
}

/// What the agents said and did, as the log has it.
struct TimelinePanel: View {
  let timeline: [AuthoringViewState.Entry]

  var body: some View {
    Panel(Text("\(Image(systemName: "text.line.first.and.arrowtriangle.forward")) Timeline")) {
      Text("\(timeline.count) \(timeline.count == 1 ? "entry" : "entries")").monospacedDigit()
    } content: {
      VStack(alignment: .leading, spacing: Space.sm) {
        ForEach(timeline) { entry in
          TimelineRow(item: entry.item)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(.horizontal, Space.lg)
      .padding(.vertical, Space.md)
    }
  }
}

private struct TimelineRow: View {
  let item: AuthoringViewState.Item

  var body: some View {
    switch item {
    case .phase(let phase):
      // A phase opens a stretch of the thread, as the rail's stage.
      HStack(spacing: Space.sm) {
        Text(phase.timelineTitle).font(.caption.weight(.semibold)).foregroundStyle(.inkSubtle)
          .textCase(.uppercase)
        Rectangle().fill(.hairline).frame(height: Stroke.hairline)
      }
      .padding(.top, Space.xs)
    case .planProposed(let plan):
      row("list.number", .inkSubtle) {
        Text("The Planner proposed ^[\(plan.intents.count) step](inflect: true)").foregroundStyle(
          .inkSubtle)
      }
    case .planRevisionRequested(let feedback):
      person { Text("Sent the plan back: \(feedback)") }
    case .planApproved(let plan):
      person { Text("Approved the plan, ^[\(plan.intents.count) step](inflect: true)") }
    case .agentStarted(let role, let model):
      row("sparkles", .glacier) {
        Text("The \(role.roleTitle) runs on \(Text(model).font(.code))")
          .foregroundStyle(.inkSubtle)
      }
    case .said(let role, let text):
      row("text.bubble", .glacier) {
        Text(text).foregroundStyle(.ink).textSelection(.enabled)
          .accessibilityLabel("\(role.roleTitle): \(text)")
      }
    case .action(let action):
      row("hand.tap", action.color) {
        HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
          Text(action.words).font(.code).foregroundStyle(.inkMuted)
          if let note = action.outcomeNote {
            Text(note).font(.callout).foregroundStyle(action.color).lineLimit(1)
              .help(action.message ?? note)
          }
        }
        .textSelection(.enabled)
      }
    case .stepMarked(let intent):
      row("checkmark.circle.fill", .pass) {
        Text("Step done: \(intent)").foregroundStyle(.ink)
      }
    case .question(let question):
      row("questionmark.bubble", .attention) {
        Text("The Operator asks: \(question.text)").foregroundStyle(.ink)
      }
    case .answer(let answer, let confirmed):
      person {
        Text(answer)
        if !confirmed.isEmpty {
          Text("Allowed \(confirmed.map { "“\($0)”" }.joined(separator: ", ")) once")
            .foregroundStyle(.inkSubtle)
        }
      }
    case .recordingFinished(let summary):
      row("film", .glacier) {
        Text("Recording ready: \(summary)").foregroundStyle(.ink)
      }
    case .recordingRejected(let feedback):
      person { Text("Rejected the recording: \(feedback)") }
    case .recordingApproved:
      person { Text("Approved the recording") }
    case .draft(let attempt):
      row("doc.text", .glacier) {
        Text(attempt > 1 ? "Wrote draft \(attempt)" : "Wrote the draft").foregroundStyle(.ink)
      }
    case .verified(_, let result):
      row(
        result.status == .passed ? "checkmark.seal.fill" : "xmark.seal.fill",
        result.status == .passed ? .pass : .fail
      ) {
        Text(result.verdict).foregroundStyle(.ink).textSelection(.enabled)
      }
    case .saved(let saved):
      row("tray.and.arrow.down.fill", .pass) {
        Text("Saved to \(Text(".crampet/flows/\(saved.path)").font(.code))").foregroundStyle(.ink)
      }
    case .log(let level, let message):
      row("terminal", level.color) {
        Text(message).font(.callout).foregroundStyle(.inkMuted).lineLimit(2)
          .textSelection(.enabled)
          .help(message)
      }
    }
  }

  private func row(
    _ symbol: String, _ color: Color, @ViewBuilder content: () -> some View
  ) -> some View {
    HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
      Image(systemName: symbol)
        .foregroundStyle(color)
        .frame(width: Space.lg)
      VStack(alignment: .leading, spacing: Space.xxs) { content() }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
  }

  /// The human's words, as the thread's other voice.
  private func person(@ViewBuilder content: () -> some View) -> some View {
    row("person.fill", .inkSubtle) {
      content().foregroundStyle(.ink)
    }
  }
}

/// The Operator's question, with the dangerous labels it asks to allow.
struct QuestionCard: View {
  let question: AuthoringViewState.Question
  let isBusy: Bool
  /// The answer, and whether it allows the question's labels.
  let answer: (String, Bool) -> Void
  @State private var text = ""

  var body: some View {
    Panel(Text("\(Image(systemName: "questionmark.bubble")) The Operator Asks")) {
      VStack(alignment: .leading, spacing: Space.md) {
        Text(question.text).foregroundStyle(.ink).textSelection(.enabled)
        if !question.confirms.isEmpty {
          HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
            StatusDot(.attention)
            Text(
              """
              \(question.confirms.map { "“\($0)”" }.joined(separator: ", ")) is a dangerous \
              action in this project. Allowing it lets the Operator do it once.
              """
            )
            .font(.callout)
            .foregroundStyle(.inkMuted)
          }
          Button("Allow Once", systemImage: "checkmark.shield") {
            answer("Yes, go ahead.", true)
          }
          .buttonStyle(.crampet(.primary))
          .disabled(isBusy)
        }
        Composer(placeholder: "Your answer", text: $text, isBusy: isBusy, action: "Answer") {
          answer($0, false)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(Space.lg)
    }
  }
}

/// The walk to review: approving writes the flow from it; rejecting starts the walk over, from a
/// clean launch, with the feedback.
struct RecordingReviewCard: View {
  let recording: AuthoringViewState.Recording
  let isBusy: Bool
  let approve: () -> Void
  let reject: (String) -> Void
  @State private var feedback = ""

  var body: some View {
    Panel(Text("\(Image(systemName: "film")) Review the Recording")) {
      VStack(alignment: .leading, spacing: Space.md) {
        Text(recording.summary).foregroundStyle(.ink).textSelection(.enabled)
        list("Steps marked", recording.steps, symbol: "checkmark.circle.fill", color: .pass)
        list(
          "Proposed checks", recording.assertions, symbol: "eye", color: .glacier)
        ReviewControls(
          placeholder: "What to do differently", feedback: $feedback, isBusy: isBusy,
          sendBack: "Reject",
          sendBackHelp: "Walk it again from a clean launch, with what to change",
          approveHelp: "Write the flow from this walk", canApprove: true, sendBackAction: reject,
          approve: approve)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(Space.lg)
    }
  }

  @ViewBuilder private func list(
    _ title: LocalizedStringKey, _ items: [String], symbol: String, color: Color
  ) -> some View {
    if !items.isEmpty {
      VStack(alignment: .leading, spacing: Space.xs) {
        SectionLabel(title)
        ForEach(Array(items.enumerated()), id: \.offset) { _, item in
          Label {
            Text(item).foregroundStyle(.ink)
          } icon: {
            Image(systemName: symbol).foregroundStyle(color)
          }
        }
      }
    }
  }
}

/// The verified draft, saved on the human's word.
struct SaveCard: View {
  let flowID: String?
  let verification: AuthoringViewState.Verification?
  let isBusy: Bool
  let save: () -> Void
  let discard: () -> Void

  var body: some View {
    Panel(Text("\(Image(systemName: "tray.and.arrow.down")) Save the Flow")) {
      VStack(alignment: .leading, spacing: Space.md) {
        if let verification {
          Label {
            Text(verification.verdict).foregroundStyle(.ink)
          } icon: {
            StatusDot(verification.status == .passed ? .pass : .fail)
          }
        }
        if let flowID {
          Text("Saving adds it to the project's flows as \(Text(flowID).font(.code)).")
            .font(.callout)
            .foregroundStyle(.inkMuted)
        }
        HStack(spacing: Space.sm) {
          Button(action: save) {
            HStack(spacing: Space.sm) {
              Label("Save", systemImage: "tray.and.arrow.down")
              KeyHint(KeyboardShortcut(.return))
            }
          }
          .buttonStyle(.crampet(.primary))
          .keyboardShortcut(.return, modifiers: .command)
          .disabled(isBusy)
          .help("Add the flow to the project (⌘↩)")
          Button("Discard", action: discard)
            .buttonStyle(.crampet(.ghost))
            .disabled(isBusy)
            .help("End the session without saving")
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(Space.lg)
    }
  }
}

/// A review's last row: words to send it back with, and the approval, on ⌘↩ as the start form's.
private struct ReviewControls: View {
  let placeholder: LocalizedStringKey
  @Binding var feedback: String
  let isBusy: Bool
  let sendBack: LocalizedStringKey
  let sendBackHelp: LocalizedStringKey
  let approveHelp: LocalizedStringKey
  let canApprove: Bool
  let sendBackAction: (String) -> Void
  let approve: () -> Void

  var body: some View {
    VStack(alignment: .leading, spacing: Space.md) {
      HairlineDivider()
      HStack(spacing: Space.sm) {
        TextField(placeholder, text: $feedback)
          .textFieldStyle(.crampet)
          .onSubmit(submit)
        Button(sendBack, action: submit)
          .buttonStyle(.crampet(.secondary))
          .disabled(isBusy || trimmed(feedback).isEmpty)
          .help(sendBackHelp)
        Button(action: approve) {
          HStack(spacing: Space.sm) {
            Label("Approve", systemImage: "checkmark")
            KeyHint(KeyboardShortcut(.return))
          }
        }
        .buttonStyle(.crampet(.primary))
        .keyboardShortcut(.return, modifiers: .command)
        .disabled(isBusy || !canApprove)
        .help(approveHelp)
      }
    }
  }

  private func submit() {
    let words = trimmed(feedback)
    guard !words.isEmpty, !isBusy else { return }
    sendBackAction(words)
    feedback = ""
  }
}

/// A line of text to send, and its button; sending clears it.
private struct Composer: View {
  let placeholder: LocalizedStringKey
  @Binding var text: String
  let isBusy: Bool
  let action: LocalizedStringKey
  let send: (String) -> Void

  var body: some View {
    HStack(spacing: Space.sm) {
      TextField(placeholder, text: $text)
        .textFieldStyle(.crampet)
        .onSubmit(submit)
      Button(action, action: submit)
        .buttonStyle(.crampet(.secondary))
        .disabled(isBusy || trimmed(text).isEmpty)
    }
  }

  private func submit() {
    let words = trimmed(text)
    guard !words.isEmpty, !isBusy else { return }
    send(words)
    text = ""
  }
}

/// The draft as the synthesis wrote it, in canonical text.
struct DraftPanel: View {
  let text: String
  let attempt: Int

  var body: some View {
    Panel(Text("\(Image(systemName: "doc.text")) Draft")) {
      if attempt > 1 { Text("Attempt \(attempt)").monospacedDigit() }
    } content: {
      Text(YAMLSyntax.highlighted(text))
        .font(.code)
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Space.lg)
        .padding(.vertical, Space.md)
        .background(.canvas)
    }
  }
}

private func trimmed(_ text: String) -> String {
  text.trimmingCharacters(in: .whitespacesAndNewlines)
}
