import CrampetAgentFeed
import CrampetDesignSystem
import CrampetEngine
import CrampetWorkspace
import SwiftUI

/// The session's one composer. Its prompt and buttons follow what the session waits on, each
/// button the `reply` `crampet author`'s prompt sends; while an agent works it's closed and stops
/// the session. Once the session ends it starts the next one.
struct AuthorComposer: View {
  let state: AuthoringViewState
  @Binding var text: String
  let planEdit: PlanEdit
  let isBusy: Bool
  let reply: (AuthoringReply) -> Void
  let approvePlan: (AuthoringViewState.Plan) -> Void
  let cancel: () -> Void
  let startAnother: (String) -> Void

  var body: some View {
    composer.onSubmit(submit)
  }

  /// Return in the field: what the session's composer sends words as now.
  private func submit() {
    switch state.phase {
    case .awaitingPlanReview: send(revise)
    case .needsInput: send(answer)
    case .awaitingReview: send(reject)
    case .done, .failed, .cancelled: send(startAnother)
    default: break
    }
  }

  @ViewBuilder private var composer: some View {
    switch state.phase {
    case .awaitingPlanReview:
      if let plan = state.plan { planReview(plan) }
    case .needsInput:
      FeedComposer(
        text: $text, prompt: Text("Reply to the Operator…")
      ) {
        if state.question?.confirms.isEmpty == false { Text("Or allow it above") }
      } actions: {
        Button("Send") { send(answer) }
          .buttonStyle(.crampet(.primary))
          .disabled(isBusy || text.trimmed.isEmpty)
      }
    case .awaitingReview:
      FeedComposer(
        text: $text, prompt: Text("What should it do differently?")
      ) {
        Button("Send Back") { send(reject) }
          .buttonStyle(.crampet(.secondary))
          .disabled(isBusy || text.trimmed.isEmpty)
          .help("Walk it again from a clean launch, with what to change")
        primary("Approve", systemImage: "checkmark", help: "Write the flow from this walk") {
          reply(.approveRecording)
        }
      }
    case .awaitingSave:
      FeedComposer(
        text: .constant(""), prompt: Text("Save the verified flow, or discard it"),
        isEditable: false
      ) {
        Button("Discard", action: cancel)
          .buttonStyle(.crampet(.ghost))
          .disabled(isBusy)
          .help("End the session without saving")
        primary("Save", systemImage: "tray.and.arrow.down", help: "Add the flow to the project") {
          reply(.save)
        }
      }
    case .done, .failed, .cancelled:
      FeedComposer(
        text: $text, prompt: Text("Describe another journey…")
      ) {
        Text(state.environment.map { "Environment \($0)" } ?? "No environment")
      } actions: {
        Button {
          send(startAnother)
        } label: {
          HStack(spacing: Space.sm) {
            Label("Author", systemImage: "sparkles")
            KeyHint(KeyboardShortcut(.return))
          }
        }
        .buttonStyle(.crampet(.agent))
        .keyboardShortcut(.return, modifiers: .command)
        .disabled(text.trimmed.isEmpty)
      }
    case nil, .planning, .preparing, .exploring, .synthesizing, .verifying:
      let title = state.live?.title ?? "Working"
      FeedComposer(
        text: .constant(""), prompt: Text("\(Text(title))…"), isEditable: false
      ) {
        if state.phase == .exploring, let progress = state.walkProgress {
          Text("\(progress) · ⌘. to stop")
        } else {
          Text("⌘. to stop")
        }
      } actions: {
        StopButton(action: cancel)
          .help("Stop the session; nothing is saved (⌘.)")
      }
    }
  }

  private func planReview(_ plan: AuthoringViewState.Plan) -> some View {
    let canApprove = planEdit.canApprove(plan)
    let unanswered = planEdit.unanswered(plan)
    return FeedComposer(
      text: $text, prompt: Text("Ask for changes to the plan…")
    ) {
      if unanswered > 0 {
        Text("Answer ^[\(unanswered) question](inflect: true) to approve")
      }
    } actions: {
      Button("Send Back") { send(revise) }
        .buttonStyle(.crampet(.secondary))
        .disabled(isBusy || text.trimmed.isEmpty)
        .help("Ask the Planner for another plan, with what to change")
      primary(
        "Approve", systemImage: "checkmark",
        help: canApprove ? "Walk this plan on the device" : "Answer the questions first"
      ) {
        approvePlan(planEdit.applied(to: plan))
      }
      .disabled(!canApprove)
    }
  }

  /// The card's main action, on ⌘↩ as the start form's.
  private func primary(
    _ title: LocalizedStringKey, systemImage: String, help: LocalizedStringKey,
    action: @escaping () -> Void
  ) -> some View {
    Button(action: action) {
      HStack(spacing: Space.sm) {
        Label(title, systemImage: systemImage)
        KeyHint(KeyboardShortcut(.return))
      }
    }
    .buttonStyle(.crampet(.primary))
    .keyboardShortcut(.return, modifiers: .command)
    .disabled(isBusy)
    .help(Text("\(Text(help)) (⌘↩)"))
  }

  private func answer(_ words: String) { reply(.answer(words, confirming: false)) }
  private func reject(_ words: String) { reply(.rejectRecording(feedback: words)) }
  private func revise(_ words: String) { reply(.revisePlan(feedback: words)) }

  /// Sends the composer's words, if any, and clears it.
  private func send(_ action: (String) -> Void) {
    let words = text.trimmed
    guard !words.isEmpty, !isBusy else { return }
    action(words)
    text = ""
  }
}
