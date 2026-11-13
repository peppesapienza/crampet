import CrampetAgentFeed
import CrampetDesignSystem
import CrampetEngine
import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// The Author screen (#41): a journey in words, then the session as a feed of the agents' turns
/// and the person's decisions, over one composer whose buttons are the `reply` `crampet author`'s
/// prompts send. The device runs on the toolbar's pick and shows in the inspector.
struct AuthorView: View {
  let model: ProjectWindowModel

  var body: some View {
    let authoring = model.authoring
    Group {
      if authoring.session == nil {
        AuthorStart(model: model)
      } else {
        AuthoringSessionView(
          authoring: authoring,
          // The card's buttons are synchronous, and showing or running the flow goes on after
          // they return.
          showFlow: { Task { await model.showAuthoredFlow() } },
          runFlow: { flowID in Task { await model.startRun(flows: [flowID]) } },
          startAnother: { intent in
            model.newFlow()
            model.authoring.intent = intent
            // The composer's action is synchronous, and the session goes on after it returns.
            Task { await model.startAuthoring() }
          })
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

/// A new flow: the journey in the composer, the environment beside it; the device is the
/// toolbar's, as a run's.
struct AuthorStart: View {
  let model: ProjectWindowModel

  var body: some View {
    @Bindable var authoring = model.authoring
    VStack(alignment: .leading, spacing: Space.lg) {
      Spacer()
      VStack(alignment: .leading, spacing: Space.sm) {
        Text("What should the flow do?").font(.title2.weight(.semibold)).foregroundStyle(.ink)
        Text(
          """
          Describe a journey. The Planner turns it into steps, the Operator walks them on the \
          simulator while you watch, and Crampet writes the flow from the walk you approve.
          """
        )
        .foregroundStyle(.inkMuted)
      }
      FeedComposer(
        text: $authoring.intent,
        prompt: Text("Sign in with the test account and open Settings")
      ) {
        HStack(spacing: Space.md) {
          Picker("Environment", selection: $authoring.environment) {
            Text("No environment").tag(String?.none)
            ForEach(authoring.environments, id: \.self) { name in
              Text("Env \(name)").tag(String?.some(name))
            }
          }
          .labelsHidden()
          .pickerStyle(.menu)
          .buttonStyle(.borderless)
          .fixedSize()
          Text("On \(model.runSetup.deviceTitle)")
        }
      } actions: {
        Button(action: start) {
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
      .onSubmit(start)
      Spacer()
      Spacer()
    }
    .frame(maxWidth: Feed<EmptyView, EmptyView>.columnWidth)
    .padding(.horizontal, Space.xl)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(.canvas)
  }

  private func start() {
    // The composer's action is synchronous, and the session goes on after it returns.
    Task { await model.startAuthoring() }
  }
}

/// A session as a feed: the header, the plan as a checklist once approved, the agents' turns and
/// the card that waits, over the composer.
struct AuthoringSessionView: View {
  let authoring: AuthoringModel
  let showFlow: () -> Void
  let runFlow: (FlowID) -> Void
  let startAnother: (String) -> Void

  @State private var reply = ""
  @State private var planEdit = PlanEdit()

  var body: some View {
    let state = authoring.state
    VStack(spacing: 0) {
      AuthoringHeader(state: state, cancel: cancelAction)
      HairlineDivider()
      let checklist = state.checklist
      if !checklist.isEmpty {
        Checklist(Text("Plan"), sections: checklist)
        HairlineDivider()
      } else if let status = state.planStatus {
        Checklist(Text("Plan"), status: status)
        HairlineDivider()
      }
      Feed {
        thread(state)
      } composer: {
        composer(state)
      }
    }
    .background(.canvas)
    .frame(minWidth: 560, minHeight: 420)
    .onChange(of: state.plan, initial: true) {
      planEdit = state.plan.map(PlanEdit.init) ?? PlanEdit()
    }
  }

  private func composer(_ state: AuthoringViewState) -> some View {
    AuthorComposer(
      state: state, text: $reply, planEdit: planEdit, isBusy: authoring.isReplying,
      reply: { send($0) },
      approvePlan: { plan in
        // A button's action is synchronous, and the replies are logged after it returns.
        Task { await authoring.approve(plan) }
      },
      cancel: { cancel() }, startAnother: startAnother)
  }

  @ViewBuilder private func thread(_ state: AuthoringViewState) -> some View {
    let feed = state.feed
    let live = state.live
    let turns = feed.operatorTurns
    if let intent = state.intent { UserMessage(intent) }
    if let failure = authoring.streamFailure {
      ReviewCard(Text("Can't read the log"), systemImage: "exclamationmark.triangle", tone: .fail) {
        Text(failure.message)
      }
    }
    ForEach(feed) { item in
      let isLast = item.id == feed.last?.id
      AuthorFeedItem(
        item: item, state: state, turn: turns[item.id], live: isLast ? live : nil,
        isLastItem: isLast)
    }
    if let live, !live.inTurn {
      AgentMessage(live.agent) {
        Trace { TraceLine(Text(live.title), systemImage: "ellipsis", status: .running) }
      }
    }
    AuthorCard(
      state: state, planEdit: $planEdit, isBusy: authoring.isReplying,
      allowOnce: { send(.answer("Yes, go ahead.", confirming: true)) },
      dontAllow: {
        // What the person typed is the reason, so the Operator can find another way.
        let words = reply.trimmed
        send(.answer(words.isEmpty ? "No, don't do that." : "No. \(words)", confirming: false))
        reply = ""
      },
      showFlow: showFlow, runFlow: runFlow)
  }

  /// While an agent works the composer's Stop ends the session, and Discard while it waits to
  /// save; the header's Cancel is for the other waits.
  private var cancelAction: (() -> Void)? {
    let state = authoring.state
    guard authoring.canCancel, state.awaitsReply, state.phase != .awaitingSave else { return nil }
    return { cancel() }
  }

  private func send(_ reply: AuthoringReply) {
    // A button's action is synchronous, and the reply is logged after it returns.
    Task { await authoring.reply(reply) }
  }

  private func cancel() {
    // A button's action is synchronous, and stopping the session takes a while.
    Task { await authoring.cancel() }
  }
}

/// The journey on one line with its flow and environment, then the session's status, the model
/// at work and the spend. The feed's markers say how long each phase took.
private struct AuthoringHeader: View {
  let state: AuthoringViewState
  let cancel: (() -> Void)?

  var body: some View {
    HStack(spacing: Space.md) {
      Text(state.intent ?? "New Flow")
        .font(.headline)
        .foregroundStyle(.ink)
        .lineLimit(1)
        .layoutPriority(1)
      Text(state.setupLine)
        .font(.subheadline.monospaced())
        .foregroundStyle(.inkSubtle)
        .lineLimit(1)
      Spacer(minLength: Space.md)
      StatusChip(Text(state.statusTitle), tone: state.statusTone)
      if let context = state.contextLine { ContextChip(Text(context)) }
      if let cancel {
        Button("Cancel", systemImage: "xmark", action: cancel)
          .labelStyle(.iconOnly)
          .buttonStyle(.crampet(.ghost, iconOnly: true))
          .help("Stop the session; nothing is saved (⌘.)")
      }
    }
    .padding(.horizontal, Space.xl)
    .padding(.vertical, Space.sm)
    .frame(minHeight: 44)
  }
}

extension [AuthoringViewState.FeedItem] {
  /// The Operator walks in turns, with the person's answers between them: each turn's number, by
  /// its item's id.
  var operatorTurns: [Int: Int] {
    var numbers: [Int: Int] = [:]
    for item in self {
      if case .turn(let turn) = item.kind, turn.role == "operator" {
        numbers[item.id] = numbers.count + 1
      }
    }
    return numbers
  }
}
