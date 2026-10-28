import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// A session the sidebar lists, followed by id from Engine: its log, then its live events. The
/// Runs screen (#43) takes over its rendering.
struct SessionDetail: View {
  let id: SessionID
  let cancel: (() -> Void)?
  /// The session moved to another phase, so the lists that show it are stale.
  let phaseChanged: () -> Void
  @State private var run: RunModel

  init(
    id: SessionID, events: some SessionEvents, cancel: (() -> Void)?,
    phaseChanged: @escaping () -> Void
  ) {
    self.id = id
    self.cancel = cancel
    self.phaseChanged = phaseChanged
    _run = State(initialValue: RunModel(sessions: events))
  }

  var body: some View {
    RunReportView(run: run, title: "Session", caption: id.description, onCancel: cancel)
      .task { await run.follow(id) }
      .onChange(of: run.state.phase) { phaseChanged() }
  }
}
