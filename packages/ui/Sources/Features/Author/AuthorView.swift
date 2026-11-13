import CrampetDesignSystem
import CrampetEngine
import CrampetWorkspace
import SwiftUI

/// The Author screen (#41): a journey in words and an environment, then the session as a thread,
/// as `crampet author` prints it. Each review is a card at the thread's end whose buttons are the
/// `reply` the CLI's prompts send. The device runs on the toolbar's pick.
struct AuthorView: View {
  let model: ProjectWindowModel

  var body: some View {
    let authoring = model.authoring
    Group {
      if authoring.session == nil {
        AuthorStartForm(model: model)
      } else {
        AuthoringSessionView(
          authoring: authoring, newFlow: { model.newFlow() },
          showFlow: { Task { await model.showAuthoredFlow() } })
      }
    }
    // Leaving the screen stops following, not the session; coming back resumes after the last
    // entry applied.
    .task(id: authoring.session) { await authoring.follow() }
    .onChange(of: authoring.state.saved) {
      // The callback is synchronous, and the flows' read is not.
      Task { await model.authoredFlowSaved() }
    }
    .alert(
      "Can't Do That", isPresented: failureIsPresented, presenting: authoring.failure
    ) { _ in
      Button("OK") { authoring.failure = nil }
    } message: { failure in
      Text("\(failure.message)\(failure.hint.map { "\n\n\($0)" } ?? "")")
    }
  }

  private var failureIsPresented: Binding<Bool> {
    Binding(
      get: { model.authoring.failure != nil },
      set: { if !$0 { model.authoring.failure = nil } })
  }
}

/// The intent and the environment; the device is the toolbar's, as a run's.
struct AuthorStartForm: View {
  let model: ProjectWindowModel

  var body: some View {
    @Bindable var authoring = model.authoring
    Page {
      PageHeader(
        Text("New Flow"),
        subtitle: Text(
          """
          Describe a journey: an agent walks it on the simulator, you review the walk, and \
          Crampet writes the flow from it.
          """))
    } content: {
      Panel {
        VStack(alignment: .leading, spacing: Space.lg) {
          VStack(alignment: .leading, spacing: Space.sm) {
            SectionLabel("Journey")
            TextField(
              "Sign in with the test account and open Settings", text: $authoring.intent,
              axis: .vertical
            )
            .lineLimit(3...8)
            .textFieldStyle(.plain)
            .font(.body)
            .padding(Space.sm)
            .background(.canvas, in: .rect(cornerRadius: Radius.control))
            .overlay {
              RoundedRectangle(cornerRadius: Radius.control)
                .strokeBorder(.hairline, lineWidth: Stroke.hairline)
            }
            .accessibilityLabel("Journey")
          }
          HStack(spacing: Space.lg) {
            Picker("Environment", selection: $authoring.environment) {
              Text("None").tag(String?.none)
              ForEach(authoring.environments, id: \.self) { name in
                Text(name).tag(String?.some(name))
              }
            }
            .fixedSize()
            Text("On \(model.runSetup.deviceTitle)")
              .font(.callout)
              .foregroundStyle(.inkSubtle)
            Spacer()
            Button {
              // The button's action is synchronous, and the session goes on after it returns.
              Task { await model.startAuthoring() }
            } label: {
              HStack(spacing: Space.sm) {
                Label("Author", systemImage: "sparkles")
                KeyHint(KeyboardShortcut(.return))
              }
            }
            .buttonStyle(.crampet(.agent))
            .keyboardShortcut(.return, modifiers: .command)
            .disabled(!authoring.canStart)
            .help("Plan the journey, then walk it on the device (⌘↩)")
          }
        }
      }
      .frame(maxWidth: 720)
    }
    .background(.canvas)
  }
}

/// A session, from its plan to its saved flow.
struct AuthoringSessionView: View {
  let authoring: AuthoringModel
  let newFlow: () -> Void
  let showFlow: () -> Void

  var body: some View {
    let state = authoring.state
    Page {
      AuthoringHeader(state: state, cancel: cancelAction)
    } content: {
      StageRail(state: state)
      if let failure = authoring.streamFailure {
        Panel { FailureMessage(title: "Can't Read the Log", text: failure.message) }
      }
      if let plan = state.plan { planPanel(plan, state: state) }
      let thread = state.timeline.thread
      if !thread.isEmpty { TimelinePanel(timeline: thread) }
      if let draft = state.draft {
        DraftPanel(text: draft.text, attempt: state.draftAttempt)
      }
      // The thread ends with what the session waits on, or what it's doing.
      card(state)
    }
    // A live thread is read from its end, where the card that waits for the human is.
    .defaultScrollAnchor(.bottom, for: .initialOffset)
    .defaultScrollAnchor(.bottom, for: .sizeChanges)
    .background(.canvas)
    .frame(minWidth: 560, minHeight: 420)
  }

  private var cancelAction: (() -> Void)? {
    guard authoring.canCancel else { return nil }
    return { cancel() }
  }

  private func planPanel(_ plan: AuthoringViewState.Plan, state: AuthoringViewState)
    -> some View
  {
    PlanPanel(
      plan: plan, isReviewing: state.phase == .awaitingPlanReview,
      isApproved: state.isPlanApproved, isBusy: authoring.isReplying,
      approve: { edited in
        // A button's action is synchronous, and the replies are logged after it returns.
        Task { await authoring.approve(edited) }
      },
      revise: { feedback in reply(.revisePlan(feedback: feedback)) })
  }

  /// What the session waits on, or how it ended.
  @ViewBuilder private func card(_ state: AuthoringViewState) -> some View {
    switch state.phase {
    case .needsInput:
      if let question = state.question {
        QuestionCard(question: question, isBusy: authoring.isReplying) { answer, confirming in
          reply(.answer(answer, confirming: confirming))
        }
      }
    case .awaitingReview:
      if let recording = state.recording {
        RecordingReviewCard(
          recording: recording, isBusy: authoring.isReplying,
          approve: { reply(.approveRecording) },
          reject: { feedback in reply(.rejectRecording(feedback: feedback)) })
      }
    case .awaitingSave:
      SaveCard(
        flowID: state.flowID?.rawValue, verification: state.verification,
        isBusy: authoring.isReplying, save: { reply(.save) }, discard: cancel)
    case .done:
      if let saved = state.saved {
        EndCard(tone: .pass, title: "Saved \(saved.flowID.rawValue)") {
          Text(".crampet/flows/\(saved.path)").font(.code).textSelection(.enabled)
        } actions: {
          Button("Show in Flows", action: showFlow).buttonStyle(.crampet(.secondary))
          Button("New Flow", systemImage: "sparkles", action: newFlow)
            .buttonStyle(.crampet(.agent))
        }
      }
    case .failed:
      EndCard(tone: .fail, title: "The Session Failed") {
        Text(state.error?.message ?? "It stopped without saying why.")
          .foregroundStyle(.inkMuted).textSelection(.enabled)
        if let hint = state.error?.hint { Text(hint).foregroundStyle(.inkSubtle) }
      } actions: {
        Button("New Flow", systemImage: "sparkles", action: newFlow).buttonStyle(.crampet(.agent))
      }
    case .cancelled:
      EndCard(tone: .neutral, title: "Cancelled") {
        Text("Nothing was saved.").foregroundStyle(.inkMuted)
      } actions: {
        Button("New Flow", systemImage: "sparkles", action: newFlow).buttonStyle(.crampet(.agent))
      }
    case nil, .planning:
      WorkingRow(
        text: state.plan == nil
          ? "The Planner is drafting a plan" : "The Planner is revising the plan")
    case .preparing: WorkingRow(text: "Building the app and preparing the simulator")
    case .exploring: WorkingRow(text: "The Operator is walking the plan on the device")
    case .synthesizing: WorkingRow(text: "Writing the flow from the recording")
    case .verifying: WorkingRow(text: "Verifying the draft from a clean launch")
    case .awaitingPlanReview:
      // The plan's panel holds its review.
      EmptyView()
    }
  }

  private func reply(_ reply: AuthoringReply) {
    // A button's action is synchronous, and the reply is logged after it returns.
    Task { await authoring.reply(reply) }
  }

  private func cancel() {
    // A button's action is synchronous, and stopping the session takes a while.
    Task { await authoring.cancel() }
  }
}

extension [AuthoringViewState.Entry] {
  /// The timeline as the thread shows it:
  /// - from the approved plan on, since the plan's panel shows what came before;
  /// - an agent's model only when it changes, since each turn starts the agent again;
  /// - no line for how the session ended, since its end card says it;
  /// - no phase divider with nothing under it before the next one.
  fileprivate var thread: [AuthoringViewState.Entry] {
    var models: [String: String] = [:]
    let kept = filter { entry in
      switch entry.item {
      case .planProposed, .planRevisionRequested, .phase(.done), .phase(.failed),
        .phase(.cancelled):
        return false
      case .agentStarted(let role, let model):
        defer { models[role] = model }
        return models[role] != model
      default:
        return true
      }
    }
    return kept.indices.compactMap { index in
      let next = kept.indices.contains(index + 1) ? kept[index + 1] : nil
      if case .phase = kept[index].item, case .phase = next?.item { return nil }
      return kept[index]
    }
  }
}

/// What the session is doing while nothing waits for the human.
private struct WorkingRow: View {
  let text: LocalizedStringKey

  var body: some View {
    HStack(spacing: Space.sm) {
      ProgressView().controlSize(.small)
      Text(text).foregroundStyle(.inkSubtle)
    }
    .padding(.horizontal, Space.lg)
  }
}

/// The intent above what's known of the session: the flow's id, the environment, the model and
/// the spend.
private struct AuthoringHeader: View {
  let state: AuthoringViewState
  let cancel: (() -> Void)?

  var body: some View {
    PageHeader {
      Text(state.intent ?? "New Flow").lineLimit(2)
    } subtitle: {
      Text(state.setupLine).lineLimit(1)
    } actions: {
      StatusBadge(state.statusTitle, tone: state.statusTone)
      Group {
        if let startedAt = state.startedAt, !state.isOver {
          ElapsedTime(since: startedAt)
        } else if let startedAt = state.startedAt, let endedAt = state.endedAt {
          Text(startedAt.duration(to: endedAt).brief)
        }
      }
      .font(.code)
      .foregroundStyle(.inkSubtle)
      .monospacedDigit()
      if let cancel {
        Button(action: cancel) {
          HStack(spacing: Space.sm) {
            Label("Cancel", systemImage: "xmark")
            KeyHint(.cancelAction)
          }
        }
        .buttonStyle(.crampet(.destructive))
        .help("Stop the session and shut its driver down; nothing is saved (⌘.)")
      }
    }
  }
}

/// Plan → Prepare → Explore → Review → Write → Verify → Save, as a run's rail.
private struct StageRail: View {
  let state: AuthoringViewState

  var body: some View {
    ScrollView(.horizontal) {
      HStack(spacing: Space.sm) {
        ForEach(Array(state.stageMarks.enumerated()), id: \.offset) { index, stage in
          if index > 0 {
            Rectangle().fill(.hairlineStrong).frame(width: Space.lg, height: Stroke.hairline)
          }
          PhaseMark(title: stage.title, mark: stage.mark)
        }
      }
    }
    .scrollIndicators(.never)
  }
}

/// A card that ends the thread: how the session ended and what to do next.
private struct EndCard<Content: View, Actions: View>: View {
  let tone: StatusTone
  let title: String
  @ViewBuilder let content: Content
  @ViewBuilder let actions: Actions

  var body: some View {
    Panel {
      HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
        StatusDot(tone)
        VStack(alignment: .leading, spacing: Space.sm) {
          Text(title).font(.headline).foregroundStyle(.ink)
          content.font(.callout)
          HStack(spacing: Space.sm) { actions }
            .padding(.top, Space.xs)
        }
      }
    }
  }
}

extension Date {
  fileprivate func duration(to end: Date) -> Duration { .seconds(end.timeIntervalSince(self)) }
}
