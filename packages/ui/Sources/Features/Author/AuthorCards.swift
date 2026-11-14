import CrampetAgentFeed
import CrampetDesignSystem
import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// The plan as the person edits it in review: its steps, each with an identity of its own so
/// editing one keeps its field, and the answers to its questions. The composer approves it.
struct PlanEdit: Equatable {
  struct Step: Identifiable, Equatable {
    let id = UUID()
    var text: String
  }

  var steps: [Step] = []
  var answers: [String: String] = [:]

  init() {}

  init(_ plan: AuthoringViewState.Plan) {
    steps = plan.intents.map { Step(text: $0) }
    answers = Dictionary(
      plan.questions.compactMap { question in question.answer.map { (question.text, $0) } },
      uniquingKeysWith: { first, _ in first })
  }

  /// `plan` with these steps and answers: what `approve` sends as the edit (D52).
  func applied(to plan: AuthoringViewState.Plan) -> AuthoringViewState.Plan {
    let answered = plan.answering(
      answers.compactMapValues { $0.trimmed.isEmpty ? nil : $0.trimmed })
    return AuthoringViewState.Plan(
      intents: steps.map(\.text.trimmed).filter { !$0.isEmpty },
      reusedFlows: plan.reusedFlows, vars: plan.vars, secrets: plan.secrets,
      questions: answered.questions)
  }

  /// The session refuses an approval with a question unanswered, or with no steps.
  func canApprove(_ plan: AuthoringViewState.Plan) -> Bool {
    let edited = applied(to: plan)
    return !edited.intents.isEmpty && edited.questions.allSatisfy { $0.answer != nil }
  }

  func unanswered(_ plan: AuthoringViewState.Plan) -> Int {
    applied(to: plan).questions.count { $0.answer == nil }
  }
}

/// What the session waits on at the feed's end, or how it ended. The replies with words go
/// through the composer; the card holds what's only the card's: the plan's fields, Allow Once.
struct AuthorCard: View {
  let state: AuthoringViewState
  @Binding var planEdit: PlanEdit
  let isBusy: Bool
  let allowOnce: () -> Void
  let dontAllow: () -> Void
  let showFlow: () -> Void
  let runFlow: (FlowID) -> Void

  var body: some View {
    switch state.phase {
    case .awaitingPlanReview:
      if let plan = state.plan {
        ReviewCard(Text("Plan · waiting for you"), systemImage: "list.number") {
          PlanEditor(plan: plan, edit: $planEdit)
        }
      }
    case .needsInput:
      if let question = state.question {
        QuestionCard(
          question: question, isBusy: isBusy, allowOnce: allowOnce, dontAllow: dontAllow)
      }
    case .awaitingReview:
      if let recording = state.recording { WalkReviewCard(recording: recording) }
    case .awaitingSave:
      ReviewCard(Text("Save the flow"), systemImage: "tray.and.arrow.down") {
        if let verification = state.verification {
          Label {
            Text(verification.verdict)
          } icon: {
            StatusDot(verification.result.status == .passed ? .pass : .fail)
          }
        }
        if let flowID = state.flowID {
          Text("Saving adds \(Text(flowID.rawValue).font(.code)) to the project's flows.")
            .font(.callout)
            .foregroundStyle(.inkMuted)
        }
      }
    case .done:
      if let saved = state.saved {
        ReviewCard(Text("Saved"), systemImage: "checkmark.circle", tone: .pass) {
          Text(".crampet/flows/\(saved.path)").font(.code).textSelection(.enabled)
        } actions: {
          Button("Show in Flows", action: showFlow).buttonStyle(.crampet(.secondary))
          Button("Run It Now") { runFlow(saved.flowID) }.buttonStyle(.crampet(.secondary))
        }
      }
    case .failed:
      ReviewCard(Text("The session failed"), systemImage: "xmark.octagon", tone: .fail) {
        Text(state.error?.message ?? "It stopped without saying why.").textSelection(.enabled)
        if let hint = state.error?.hint { Text(hint).font(.callout).foregroundStyle(.inkMuted) }
      }
    case .cancelled:
      ReviewCard(Text("Cancelled"), systemImage: "xmark.circle", tone: .neutral) {
        Text("Nothing was saved.").foregroundStyle(.inkMuted)
      }
    case nil, .planning, .preparing, .exploring, .synthesizing, .verifying:
      EmptyView()
    }
  }
}

/// The plan's steps to edit, move and remove, and its questions to answer; the flows it runs
/// first and the values it needs above them.
private struct PlanEditor: View {
  let plan: AuthoringViewState.Plan
  @Binding var edit: PlanEdit

  var body: some View {
    VStack(alignment: .leading, spacing: Space.md) {
      let values = plan.vars + plan.secrets
      if !plan.reusedFlows.isEmpty || !values.isEmpty {
        HStack(alignment: .firstTextBaseline, spacing: Space.md) {
          if !plan.reusedFlows.isEmpty {
            names("Runs first", plan.reusedFlows.map(\.rawValue))
          }
          if !values.isEmpty { names("Needs", values) }
        }
      }
      VStack(alignment: .leading, spacing: Space.sm) {
        ForEach(Array(edit.steps.enumerated()), id: \.element.id) { index, step in
          HStack(spacing: Space.sm) {
            Text("\(index + 1).")
              .monospacedDigit()
              .foregroundStyle(.inkSubtle)
              .frame(minWidth: Space.lg, alignment: .trailing)
            TextField("What the step does", text: $edit.steps[index].text, axis: .vertical)
              .textFieldStyle(.crampet)
            Button("Move Up", systemImage: "arrow.up") { move(index) }
              .disabled(index == 0)
            Button("Remove Step", systemImage: "minus.circle") { edit.steps.remove(at: index) }
              .disabled(edit.steps.count == 1)
          }
          .labelStyle(.iconOnly)
          .buttonStyle(.crampet(.ghost, iconOnly: true))
        }
        Button("Add Step", systemImage: "plus") { edit.steps.append(.init(text: "")) }
          .buttonStyle(.crampet(.ghost))
      }
      ForEach(plan.questions, id: \.text) { question in
        VStack(alignment: .leading, spacing: Space.xs) {
          Text(question.text).fontWeight(.medium)
          TextField("Your answer", text: answer(to: question.text))
            .textFieldStyle(.crampet)
        }
      }
    }
  }

  private func names(_ title: LocalizedStringKey, _ names: [String]) -> some View {
    HStack(alignment: .firstTextBaseline, spacing: Space.xs) {
      Text(title).foregroundStyle(.inkSubtle)
      Text(names.joined(separator: ", ")).font(.code).foregroundStyle(.inkMuted)
    }
    .font(.callout)
  }

  private func answer(to question: String) -> Binding<String> {
    Binding(get: { edit.answers[question] ?? "" }, set: { edit.answers[question] = $0 })
  }

  private func move(_ index: Int) {
    guard index > 0 else { return }
    edit.steps.swapAt(index, index - 1)
  }
}

/// The Operator's question; one that names dangerous labels can be allowed here, once.
private struct QuestionCard: View {
  let question: AuthoringViewState.Question
  let isBusy: Bool
  let allowOnce: () -> Void
  let dontAllow: () -> Void

  var body: some View {
    if question.confirms.isEmpty {
      ReviewCard(Text("The Operator asks"), systemImage: "questionmark.bubble") {
        Text(question.text).textSelection(.enabled)
      }
    } else {
      ReviewCard(Text("The Operator needs your OK"), systemImage: "checkmark.shield") {
        Text(question.text).textSelection(.enabled)
        Text(
          """
          \(question.confirms.map { "“\($0)”" }.joined(separator: ", ")) is marked dangerous in \
          this project. Allowing it lets the Operator do it once.
          """
        )
        .font(.callout)
        .foregroundStyle(.inkMuted)
      } actions: {
        // No keyboard shortcut: allowing a dangerous action takes a deliberate click.
        Button("Allow Once", systemImage: "checkmark.shield", action: allowOnce)
          .buttonStyle(.crampet(.primary))
          .disabled(isBusy)
        Button("Don't Allow", action: dontAllow)
          .buttonStyle(.crampet(.secondary))
          .disabled(isBusy)
          .help("Tell the Operator no, with what you typed as the reason")
      }
    }
  }
}

/// The walk to approve: the steps the Operator marked and the checks it proposes. What it said
/// it did is its turn's last line, just above.
private struct WalkReviewCard: View {
  let recording: AuthoringViewState.Recording

  var body: some View {
    ReviewCard(Text("Review the walk"), systemImage: "film") {
      if recording.steps.isEmpty && recording.assertions.isEmpty {
        Text("The Operator marked no steps and proposed no checks.").foregroundStyle(.inkMuted)
      }
      VStack(alignment: .leading, spacing: Space.xs) {
        ForEach(Array(recording.steps.enumerated()), id: \.offset) { index, step in
          Label {
            Text("Step \(index + 1) · \(step)")
          } icon: {
            Image(systemName: "checkmark.circle.fill").foregroundStyle(.pass)
          }
        }
        ForEach(Array(recording.assertions.enumerated()), id: \.offset) { _, check in
          Label {
            Text("Check · \(check)")
          } icon: {
            Image(systemName: "eye").foregroundStyle(.glacier)
          }
        }
      }
      Text(
        """
        Approving writes the flow from this walk. Sending it back walks again from a clean \
        launch, with what you write below.
        """
      )
      .font(.callout)
      .foregroundStyle(.inkSubtle)
    }
  }
}

extension String {
  var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}
