import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// A recorded session's run, replayed from its event log into `RunViewState`: the Debug menu's
/// Open Session Log… (#39). The Runs screen (#43) takes over its rendering.
public struct RecordedSessionView: View {
  public static let windowID = "recorded-session"

  @State private var model: RecordedSessionModel

  /// - Parameter location: a session folder, or the `events.ndjson` in one.
  public init(location: URL) {
    _model = State(initialValue: RecordedSessionModel(location: location))
  }

  public var body: some View {
    let state = model.run.state
    ScrollView {
      VStack(alignment: .leading, spacing: Space.lg) {
        header(state)
        if let failure = model.run.failure {
          Panel { Message(title: "Can't Read the Log", text: failure.message, tone: .fail) }
        }
        if let error = state.error {
          Panel { Message(title: "The Session Failed", text: error.message, tone: .fail) }
        }
        ForEach(state.flows) { flow in
          Panel { FlowSection(flow: flow) }
        }
        if !state.log.isEmpty {
          Panel { LogSection(lines: state.log) }
        }
      }
      .padding(Space.xl)
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .background(.canvas)
    .frame(minWidth: 560, minHeight: 420)
    .navigationTitle(model.name)
    .navigationSubtitle("Recorded Session")
    .task { await model.replay() }
  }

  private func header(_ state: RunViewState) -> some View {
    VStack(alignment: .leading, spacing: Space.sm) {
      HStack(spacing: Space.sm) {
        Text(model.name)
          .font(.title2.weight(.semibold))
          .foregroundStyle(.ink)
        StatusBadge(state.phaseTitle, tone: state.phaseTone)
      }
      HStack(spacing: Space.lg) {
        if let run = state.run {
          Text(run.id.description).font(.code)
        }
        Text("\(state.passedFlowCount) passed · \(state.failedFlowCount) failed")
        if let duration = state.duration {
          Text(duration.brief)
        }
      }
      .font(.callout)
      .foregroundStyle(.inkMuted)
      Text(model.folder.path(percentEncoded: false))
        .font(.caption)
        .foregroundStyle(.inkSubtle)
        .lineLimit(1)
        .truncationMode(.head)
    }
  }
}

/// A flat content panel: surface on canvas, a hairline instead of a shadow (D56).
private struct Panel<Content: View>: View {
  @ViewBuilder let content: Content

  var body: some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    content
      .padding(Space.lg)
      .frame(maxWidth: .infinity, alignment: .leading)
      .background(.surface, in: shape)
      .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
  }
}

private struct Message: View {
  let title: LocalizedStringKey
  let text: String
  let tone: StatusTone

  var body: some View {
    HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
      StatusDot(tone)
      VStack(alignment: .leading, spacing: Space.xs) {
        Text(title).font(.headline).foregroundStyle(.ink)
        Text(text).font(.callout).foregroundStyle(.inkMuted).textSelection(.enabled)
      }
    }
  }
}

private struct FlowSection: View {
  let flow: RunViewState.FlowProgress

  var body: some View {
    VStack(alignment: .leading, spacing: Space.md) {
      HStack(spacing: Space.sm) {
        Text(flow.id.description)
          .font(.code.weight(.medium))
          .foregroundStyle(.ink)
        Spacer()
        if let result = flow.result {
          Text(Duration.milliseconds(result.durationMs).brief)
            .font(.callout)
            .foregroundStyle(.inkMuted)
        }
        StatusBadge(flow.statusTitle, tone: flow.tone)
      }
      if let error = flow.result?.error {
        Text(error.message)
          .font(.callout)
          .foregroundStyle(.fail)
          .textSelection(.enabled)
      }
      VStack(alignment: .leading, spacing: Space.xs) {
        ForEach(Array(flow.steps.enumerated()), id: \.offset) { _, step in
          StepLine(step: step, isCalled: step.flowID != flow.id)
        }
      }
    }
  }
}

private struct StepLine: View {
  let step: RunViewState.StepProgress
  /// A called flow's step (`runFlow`), indented under its caller.
  let isCalled: Bool

  var body: some View {
    HStack(spacing: Space.sm) {
      StatusDot(step.tone)
      Text(step.path.description)
        .font(.code)
        .foregroundStyle(.inkSubtle)
      Text(step.intent)
        .font(.callout)
        .foregroundStyle(.ink)
        .lineLimit(1)
      Spacer()
      if let result = step.result {
        Text(Duration.milliseconds(result.durationMs).brief)
          .font(.caption)
          .foregroundStyle(.inkSubtle)
      }
    }
    .padding(.leading, isCalled ? Space.lg : 0)
  }
}

private struct LogSection: View {
  let lines: [RunViewState.LogLine]

  var body: some View {
    VStack(alignment: .leading, spacing: Space.sm) {
      Text("Log").font(.headline).foregroundStyle(.ink)
      // One Text, so a selection can span lines (docs/09, SwiftUI notes).
      Text(lines.map(\.message).joined(separator: "\n"))
        .font(.code)
        .foregroundStyle(.inkMuted)
        .textSelection(.enabled)
    }
  }
}

#Preview("Fixture flows, dark") {
  RecordedSessionView(location: SessionReplay.fixture("fixture-flows").folder)
    .preferredColorScheme(.dark)
}

#Preview("Fixture flows, light") {
  RecordedSessionView(location: SessionReplay.fixture("fixture-flows").folder)
    .preferredColorScheme(.light)
}
