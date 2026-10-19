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
      LazyVStack(alignment: .leading, spacing: Space.lg) {
        header(state)
        if let failure = model.run.failure {
          Panel { FailureMessage(title: "Can't Read the Log", text: failure.message) }
        }
        if let error = state.error {
          Panel { FailureMessage(title: "The Session Failed", text: error.message) }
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
        StatusBadge(state.statusTitle, tone: state.statusTone)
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

private struct FailureMessage: View {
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
          Text(result.duration.brief)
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
      LazyVStack(alignment: .leading, spacing: Space.xs) {
        // A step's path repeats in a called flow, so rows are told apart by position.
        ForEach(flow.steps.indices, id: \.self) { index in
          StepLine(step: flow.steps[index], isCalled: flow.steps[index].flowID != flow.id)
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
        Text(result.duration.brief)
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

#if DEBUG
  #Preview("Fixture flows, dark") {
    RecordedSessionView(location: SessionReplay.fixture("fixture-flows").folder)
      .preferredColorScheme(.dark)
  }

  #Preview("Fixture flows, light") {
    RecordedSessionView(location: SessionReplay.fixture("fixture-flows").folder)
      .preferredColorScheme(.light)
  }
#endif
