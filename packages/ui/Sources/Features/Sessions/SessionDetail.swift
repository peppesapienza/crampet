import CrampetPrimitives
import CrampetWorkspace
import SwiftUI

/// A session the sidebar lists, followed by id from Engine: its log, then its live events. The
/// Runs screen (#43) takes over its rendering.
struct SessionDetail: View {
  let id: SessionID
  let cancel: () -> Void
  @State private var run: RunModel

  init(id: SessionID, events: some SessionEvents, cancel: @escaping () -> Void) {
    self.id = id
    self.cancel = cancel
    _run = State(initialValue: RunModel(sessions: events))
  }

  var body: some View {
    RunReportView(run: run, title: "Session", caption: id.description, onCancel: cancel)
      .task { await run.follow(id) }
  }
}
