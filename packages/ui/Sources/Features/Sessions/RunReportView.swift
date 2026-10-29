import CrampetDesignSystem
import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// A run session's page, as the prototype's run: what ran and where, the session's phases, its
/// flows, the chosen flow's steps and the log. The chosen flow is the running one until another
/// is clicked. With its evidence, an Evidence tab beside the run lists the files it wrote.
struct RunReportView: View {
  let run: RunModel
  /// The page's title before any flow has started.
  let title: String
  let caption: String?
  /// Stops the session; a page that can't has none, as a recorded log's.
  var onCancel: (() -> Void)?
  /// The session's evidence and which tab shows; without them, the run's page lists the paths.
  var evidence: (model: EvidenceModel, tab: Binding<ProjectWindowModel.SessionTab>)?
  @State private var chosenFlow: FlowID?

  var body: some View {
    let state = run.state
    ScrollView {
      LazyVStack(alignment: .leading, spacing: Space.lg) {
        RunHeader(state: state, title: title, caption: caption, onCancel: onCancel)
        PhaseStepper(state: state)
        if let evidence {
          TabPicker(
            selection: evidence.tab,
            tabs: [(.run, "Run"), (.evidence, "Evidence \(evidence.model.count)")]
          )
          // Here rather than on the tab, so its count is right before it's opened. A flow's
          // files appear when it finishes, and its stop with them.
          .task(id: EvidenceProgress(model: evidence.model, run: state)) {
            await evidence.model.load(in: state)
          }
        }
        if let evidence, evidence.tab.wrappedValue == .evidence {
          EvidenceTab(model: evidence.model, run: state)
        } else {
          runContent(state)
        }
      }
      .padding(Space.xl)
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .background(.canvas)
    .frame(minWidth: 560, minHeight: 420)
  }

  @ViewBuilder private func runContent(_ state: RunViewState) -> some View {
    if let failure = run.failure {
      Panel { FailureMessage(title: "Can't Read the Log", text: failure.message) }
    }
    if let error = state.error {
      Panel { FailureMessage(title: "The Session Failed", text: error.message) }
    }
    if !state.flows.isEmpty {
      let shown = shownFlow(in: state)
      FlowsPanel(state: state, chosen: shown?.id) { chosenFlow = $0 }
      if let shown { StepsPanel(flow: shown, state: state) }
      let paths = state.artifacts + (shown?.artifacts ?? [])
      if evidence == nil, !paths.isEmpty { EvidencePanel(paths: paths) }
    }
    if !state.log.isEmpty {
      LogPanel(lines: state.log)
    }
  }

  /// The clicked flow, else the running one, else the first that failed, else the first.
  private func shownFlow(in state: RunViewState) -> RunViewState.FlowProgress? {
    state.flows.first { $0.id == chosenFlow } ?? state.running
      ?? state.flows.first { $0.tone == .fail } ?? state.flows.first
  }
}

/// What ran, where and how it went: `smoke` above `From the CLI · env local · iPhone 17 · …`.
private struct RunHeader: View {
  let state: RunViewState
  let title: String
  let caption: String?
  let onCancel: (() -> Void)?

  var body: some View {
    HStack(alignment: .top, spacing: Space.lg) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text(state.title ?? title)
          .font(.title2.weight(.semibold))
          .foregroundStyle(.ink)
        Text(state.setupLine)
          .font(.callout)
          .foregroundStyle(.inkSubtle)
        if let caption {
          Text(caption)
            .font(.caption.monospaced())
            .foregroundStyle(.inkSubtle)
            .truncationMode(.head)
            .textSelection(.enabled)
        }
      }
      .lineLimit(1)
      Spacer(minLength: Space.md)
      StatusBadge(state.statusTitle, tone: state.statusTone)
      RunClock(state: state)
      if let onCancel, !state.phase.isTerminal {
        Button(action: onCancel) {
          HStack(spacing: Space.xs + Space.xxs) {
            Label("Cancel", systemImage: "xmark")
            KeyHint(.cancelAction)
          }
        }
        .buttonStyle(.crampet(.destructive))
        .help("Stop the run and shut its driver down (⌘.)")
      }
    }
  }
}

/// How long the run took, or has been going: it counts while the session is live.
private struct RunClock: View {
  let state: RunViewState

  var body: some View {
    Group {
      if let duration = state.duration {
        Text(duration.brief)
      } else if let startedAt = state.startedAt, !state.phase.isTerminal {
        ElapsedTime(since: startedAt)
      }
    }
    .font(.code)
    .foregroundStyle(.inkSubtle)
    .monospacedDigit()
  }
}

/// The session's state machine as a rail: Queued → Building → Preparing Device → Executing →
/// Completed, with where an error or a cancel stopped it.
private struct PhaseStepper: View {
  let state: RunViewState

  var body: some View {
    ScrollView(.horizontal) {
      HStack(spacing: Space.sm) {
        ForEach(Array(state.phaseMarks.enumerated()), id: \.offset) { index, phase in
          if index > 0 {
            Rectangle().fill(.hairlineStrong).frame(width: Space.xl, height: Stroke.hairline)
          }
          PhaseMark(title: phase.title, mark: phase.mark)
        }
      }
    }
    .scrollIndicators(.never)
  }
}

private struct PhaseMark: View {
  let title: LocalizedStringKey
  let mark: RunViewState.PhaseMark

  private static let diameter: CGFloat = 18

  var body: some View {
    HStack(spacing: Space.xs + Space.xxs) {
      ZStack {
        Circle().fill(fill)
        Circle().strokeBorder(stroke, lineWidth: 1.5)
        switch mark {
        case .done: Image(systemName: "checkmark").font(.caption2.bold()).foregroundStyle(.pass)
        case .failed: Image(systemName: "xmark").font(.caption2.bold()).foregroundStyle(.fail)
        case .stopped: Image(systemName: "minus").font(.caption2.bold()).foregroundStyle(.inkMuted)
        case .now: StatusDot(.running).scaleEffect(0.75)
        case .pending: EmptyView()
        }
      }
      .frame(width: Self.diameter, height: Self.diameter)
      Text(title)
        .font(.callout.weight(mark == .now ? .medium : .regular))
        .foregroundStyle(mark == .pending ? .inkSubtle : mark == .now ? .ink : .inkMuted)
        .fixedSize()
    }
    .accessibilityElement(children: .combine)
  }

  private var fill: Color {
    switch mark {
    case .done: .pass.wash
    case .failed: .fail.wash
    case .now, .stopped, .pending: .clear
    }
  }

  private var stroke: Color {
    switch mark {
    case .done: .pass
    case .failed: .fail
    case .now: .running
    case .stopped, .pending: .hairlineStrong
    }
  }
}

private struct FlowsPanel: View {
  let state: RunViewState
  let chosen: FlowID?
  let choose: (FlowID) -> Void

  var body: some View {
    TitledPanel(title: Text("Flows")) {
      HStack(spacing: Space.xs) {
        Text("\(state.flows.count) \(state.flows.count == 1 ? "flow" : "flows")")
        if let duration = state.duration {
          Text("·")
          Text(duration.brief)
        }
      }
      .monospacedDigit()
    } content: {
      ForEach(state.flows) { flow in
        if flow.id != state.flows.first?.id { HairlineDivider() }
        Button {
          choose(flow.id)
        } label: {
          FlowLine(flow: flow, name: state.name(of: flow.id), isChosen: flow.id == chosen)
        }
        .buttonStyle(.plain)
      }
    }
  }
}

/// A flow of the run: its status, name and id, verdict and time.
private struct FlowLine: View {
  let flow: RunViewState.FlowProgress
  let name: String?
  let isChosen: Bool
  @State private var isHovered = false

  var body: some View {
    HStack(spacing: Space.md) {
      StatusDot(flow.tone)
      HStack(spacing: Space.sm) {
        Text(name ?? flow.id.rawValue).foregroundStyle(.ink)
        if name != nil {
          Text(flow.id.rawValue).font(.code).foregroundStyle(.inkSubtle)
        }
      }
      .lineLimit(1)
      Spacer(minLength: Space.md)
      if let result = flow.result {
        StatusBadge(result.status.title, tone: result.status.tone)
        Text(result.duration.brief)
          .font(.code)
          .foregroundStyle(.inkSubtle)
          .monospacedDigit()
      } else {
        StatusBadge(
          flow.isStopped ? "Stopped" : flow.steps.last?.path.description ?? "Starting",
          tone: flow.tone)
      }
    }
    .padding(.horizontal, Space.md + Space.xxs)
    .padding(.vertical, Space.sm + Space.xxs)
    .background(background)
    .contentShape(.rect)
    .onHover { isHovered = $0 }
    .accessibilityAddTraits(isChosen ? .isSelected : [])
  }

  private var background: Color {
    if isChosen {
      .raised
    } else if isHovered {
      .raised.opacity(0.6)
    } else if flow.isLive {
      .running.wash
    } else {
      .clear
    }
  }
}

/// The chosen flow's steps, a called flow's under the step that called it.
private struct StepsPanel: View {
  let flow: RunViewState.FlowProgress
  let state: RunViewState

  var body: some View {
    TitledPanel(title: Text(state.name(of: flow.id) ?? flow.id.rawValue)) {
      Text(flow.id.rawValue).font(.code)
    } content: {
      if let error = flow.result?.error {
        Text(error.message)
          .font(.callout)
          .foregroundStyle(.fail)
          .textSelection(.enabled)
          .frame(maxWidth: .infinity, alignment: .leading)
          .padding(.horizontal, Space.md + Space.xxs)
          .padding(.vertical, Space.sm + Space.xxs)
          .background(.fail.wash)
        HairlineDivider()
      }
      // A step's path repeats in a called flow, so rows are told apart by position.
      ForEach(flow.steps.indices, id: \.self) { index in
        if index > 0 { HairlineDivider() }
        let step = flow.steps[index]
        StepLine(
          step: step, definition: state.definition(of: step), isCalled: step.flowID != flow.id)
      }
    }
  }
}

/// A step as it ran: its path, intent, action and selector, and its result.
private struct StepLine: View {
  let step: RunViewState.StepProgress
  let definition: StepRow?
  let isCalled: Bool

  var body: some View {
    HStack(alignment: .top, spacing: Space.md) {
      Text(step.path.description)
        .font(.code)
        .foregroundStyle(.inkSubtle)
        .frame(minWidth: 34, alignment: .leading)
        .fixedSize()
      VStack(alignment: .leading, spacing: Space.xs) {
        Text(step.intent).foregroundStyle(.ink)
        if let definition {
          HStack(spacing: Space.sm) {
            Text(definition.action).font(.code).foregroundStyle(.glacier)
            if let selector = definition.selector { CodeChip(selector) }
            if let detail = definition.detail { CodeChip(detail, isValue: true) }
          }
        }
        if let error = step.result?.error {
          Text(error.message)
            .font(.callout)
            .foregroundStyle(.fail)
            .textSelection(.enabled)
        }
      }
      Spacer(minLength: Space.md)
      result
    }
    .padding(.leading, isCalled ? Space.lg : 0)
    .padding(.horizontal, Space.md + Space.xxs)
    .padding(.vertical, Space.sm + Space.xxs)
    .background(background)
  }

  @ViewBuilder private var result: some View {
    if let result = step.result {
      HStack(spacing: Space.sm) {
        Text(result.duration.brief)
          .font(.code)
          .foregroundStyle(.inkSubtle)
          .monospacedDigit()
        switch result.status {
        case .passed: Image(systemName: "checkmark").foregroundStyle(.pass)
        case .failed: Image(systemName: "xmark").foregroundStyle(.fail)
        case .skipped: Image(systemName: "minus").foregroundStyle(.inkSubtle)
        }
      }
      .font(.callout.weight(.semibold))
    } else {
      StatusBadge(step.isStopped ? "stopped" : "running", tone: step.tone)
    }
  }

  private var background: Color {
    switch step.result?.status {
    case nil: step.isStopped ? .clear : .running.wash
    case .failed: .fail.wash
    case .passed, .skipped: .clear
    }
  }
}

/// The files the session wrote as evidence (D30): its own, then the shown flow's, as paths under
/// `artifacts/`.
private struct EvidencePanel: View {
  let paths: [String]

  var body: some View {
    TitledPanel(title: Text("Evidence")) {
      Text("\(paths.count) \(paths.count == 1 ? "file" : "files")").monospacedDigit()
    } content: {
      // One Text, so a selection can span lines (docs/09, SwiftUI notes).
      Text(paths.joined(separator: "\n"))
        .font(.caption.monospaced())
        .foregroundStyle(.inkMuted)
        .lineSpacing(Space.xxs)
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Space.md + Space.xxs)
        .padding(.vertical, Space.sm + Space.xxs)
    }
  }
}

/// The session's log as a console: each line's level in its colour, then its message.
private struct LogPanel: View {
  let lines: [RunViewState.LogLine]

  var body: some View {
    TitledPanel(title: Text("\(Image(systemName: "terminal")) Log")) {
      Text("\(lines.count) \(lines.count == 1 ? "line" : "lines")").monospacedDigit()
    } content: {
      // One Text, so a selection can span lines (docs/09, SwiftUI notes).
      lines.enumerated().reduce(Text(verbatim: "")) { text, numbered in
        let (index, line) = numbered
        let level = Text(line.level.rawValue).foregroundStyle(line.level.color)
        return Text("\(text)\(index == 0 ? "" : "\n")\(level)  \(line.message)")
      }
      .font(.caption.monospaced())
      .foregroundStyle(.inkSubtle)
      .lineSpacing(Space.xxs)
      .textSelection(.enabled)
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(.horizontal, Space.md + Space.xxs)
      .padding(.vertical, Space.sm + Space.xxs)
      .background(.canvas)
    }
  }
}

struct FailureMessage: View {
  let title: LocalizedStringKey
  let text: String

  var body: some View {
    HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
      StatusDot(.fail)
      VStack(alignment: .leading, spacing: Space.xs) {
        Text(title).font(.headline).foregroundStyle(.ink)
        Text(text).font(.callout).foregroundStyle(.inkMuted).textSelection(.enabled)
      }
    }
  }
}

/// What reloads a session's evidence: another session, or another of its flows finishing.
private struct EvidenceProgress: Hashable {
  let model: ObjectIdentifier
  let finishedFlows: Int
  let flows: Int
  let isOver: Bool

  @MainActor init(model: EvidenceModel, run: RunViewState) {
    self.model = ObjectIdentifier(model)
    finishedFlows = run.finishedFlowCount
    flows = run.flows.count
    isOver = run.phase.isTerminal
  }
}
