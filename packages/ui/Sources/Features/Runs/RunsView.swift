import CrampetDesignSystem
import CrampetEngine
import CrampetWorkspace
import SwiftUI

/// The project's runs, newest first, as the prototype's Runs page: a row per session, a click
/// follows it. Every session the index lists is here, from the app, the CLI or CI.
struct RunsView: View {
  let model: ProjectWindowModel
  @State private var isChoosingFlows = false

  var body: some View {
    let sessions = model.sessions.sessions
    ScrollView {
      VStack(alignment: .leading, spacing: Space.lg) {
        header
        if sessions.isEmpty {
          ContentUnavailableView(
            "No Runs Yet", systemImage: "play.square",
            description: Text("Run the project's flows, here or with `crampet run`."))
        } else {
          table(sessions)
        }
      }
      .padding(Space.xl)
    }
    .sheet(isPresented: $isChoosingFlows) {
      if let flows = model.flows {
        NewRunSheet(model: model, flows: flows)
      }
    }
  }

  private var header: some View {
    HStack(alignment: .top, spacing: Space.lg) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text("Runs").font(.title2.weight(.semibold))
        Text("Every run of this project, newest first")
          .font(.callout)
          .foregroundStyle(.inkSubtle)
      }
      Spacer(minLength: Space.md)
      Button("New Run", systemImage: "play.fill") { isChoosingFlows = true }
        .buttonStyle(.crampet(.primary))
        .disabled(model.flows == nil || model.runSetup.isStarting)
    }
  }

  private func table(_ sessions: [SessionSummary]) -> some View {
    let shape = RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    return VStack(spacing: 0) {
      RunsHeaderRow()
      ForEach(sessions) { session in
        Rectangle().fill(.hairline).frame(height: Stroke.hairline)
        Button {
          model.route = .session(session.id)
        } label: {
          RunsRow(session: session)
        }
        .buttonStyle(RunsRowButtonStyle())
        .accessibilityHint("Opens the run")
      }
    }
    .background(.surface, in: shape)
    .overlay { shape.strokeBorder(.hairline, lineWidth: Stroke.hairline) }
    .clipShape(shape)
  }
}

private enum RunsColumns {
  static let started: CGFloat = 96
  static let result: CGFloat = 120
  static let flows: CGFloat = 56
  static let duration: CGFloat = 72
}

private struct RunsHeaderRow: View {
  var body: some View {
    HStack(spacing: Space.md) {
      Text("Started").frame(width: RunsColumns.started, alignment: .leading)
      Text("Selection").frame(maxWidth: .infinity, alignment: .leading)
      Text("Result").frame(width: RunsColumns.result, alignment: .leading)
      Text("Flows").frame(width: RunsColumns.flows, alignment: .trailing)
      Text("Duration").frame(width: RunsColumns.duration, alignment: .trailing)
    }
    .font(.caption.weight(.medium))
    .foregroundStyle(.inkSubtle)
    .lineLimit(1)
    .padding(.horizontal, Space.md)
    .padding(.vertical, Space.sm)
  }
}

private struct RunsRow: View {
  let session: SessionSummary

  var body: some View {
    HStack(spacing: Space.md) {
      Text(session.startedAt.age(at: .now))
        .foregroundStyle(.inkSubtle)
        .frame(width: RunsColumns.started, alignment: .leading)
      Text(session.title)
        .fontWeight(.medium)
        .foregroundStyle(.ink)
        .lineLimit(1)
        .frame(maxWidth: .infinity, alignment: .leading)
      StatusBadge(LocalizedStringKey(session.resultTitle), tone: session.tone)
        .frame(width: RunsColumns.result, alignment: .leading)
      Text(session.flowsText)
        .monospacedDigit()
        .frame(width: RunsColumns.flows, alignment: .trailing)
      Group {
        if let duration = session.duration {
          Text(duration.brief)
        } else {
          ElapsedTime(since: session.startedAt)
        }
      }
      .font(.code)
      .foregroundStyle(.inkSubtle)
      .monospacedDigit()
      .frame(width: RunsColumns.duration, alignment: .trailing)
    }
    .padding(.horizontal, Space.md)
    .padding(.vertical, Space.sm)
    .contentShape(.rect)
  }
}

/// How long a session has run so far, counting while it does.
private struct ElapsedTime: View {
  let since: Date

  var body: some View {
    TimelineView(.periodic(from: .now, by: 1)) { timeline in
      Text(Duration.seconds(max(0, timeline.date.timeIntervalSince(since)).rounded()).brief)
    }
  }
}

/// A row that raises on hover and press, as the prototype's table rows do.
private struct RunsRowButtonStyle: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View {
    Row(configuration: configuration)
  }

  private struct Row: View {
    let configuration: Configuration
    @State private var isHovered = false

    var body: some View {
      configuration.label
        .background(configuration.isPressed || isHovered ? Color.raised : .clear)
        .onHover { isHovered = $0 }
    }
  }
}

/// The inspector beside the runs: how many there are and how they ended.
struct RunsSummarySection: View {
  let sessions: [SessionSummary]

  var body: some View {
    Section("Runs") {
      LabeledContent("Total") { Text("\(sessions.count)").monospacedDigit() }
      LabeledContent("Running") { Text("\(count(.running))").monospacedDigit() }
      LabeledContent("Passed") { Text("\(count(.pass))").monospacedDigit() }
      LabeledContent("Failed") { Text("\(count(.fail))").monospacedDigit() }
    }
  }

  private func count(_ tone: StatusTone) -> Int {
    sessions.count { $0.tone == tone }
  }
}
