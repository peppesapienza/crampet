import CrampetDesignSystem
import CrampetEngine
import CrampetWorkspace
import SwiftUI

/// The project's runs, newest first, as the prototype's Runs page: a row per session, a click
/// follows it. Every session the index lists is here, from the app, the CLI or CI.
struct RunsView: View {
  let model: ProjectWindowModel
  @State private var isChoosingFlows = false
  @State private var page = 0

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

  private static let pageSize = 25

  private func table(_ sessions: [SessionSummary]) -> some View {
    let pageCount = (sessions.count + Self.pageSize - 1) / Self.pageSize
    let current = min(page, pageCount - 1)
    let visible = sessions.dropFirst(current * Self.pageSize).prefix(Self.pageSize)
    return VStack(spacing: 0) {
      RunsHeaderRow()
      ForEach(visible) { session in
        HairlineDivider()
        Button {
          model.route = .session(session.id)
        } label: {
          RunsRow(session: session)
        }
        .buttonStyle(TableRowButtonStyle())
        .accessibilityHint("Opens the run")
      }
      if pageCount > 1 {
        HairlineDivider()
        HStack(spacing: Space.md) {
          Text(
            "\(current * Self.pageSize + 1)–\(current * Self.pageSize + visible.count) of \(sessions.count)"
          )
          .font(.caption)
          .foregroundStyle(.inkSubtle)
          .monospacedDigit()
          Spacer()
          Button("Previous", systemImage: "chevron.left") { page = current - 1 }
            .disabled(current == 0)
          Button("Next", systemImage: "chevron.right") { page = current + 1 }
            .disabled(current >= pageCount - 1)
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.crampet(.ghost, iconOnly: true))
        .padding(.horizontal, Space.md)
        .padding(.vertical, Space.sm)
      }
    }
    .tableSurface()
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
      TimelineView(.everyMinute) { timeline in
        Text(session.startedAt.age(at: timeline.date))
      }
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
        } else if session.state.isTerminal {
          // Ended without a time, as a killed run's log does: nothing to count.
          Text("–")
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
