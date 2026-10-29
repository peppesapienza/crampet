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
  let evidence: EvidenceModel?
  @Binding var tab: ProjectWindowModel.SessionTab
  @State private var run: RunModel

  init(
    id: SessionID, events: some SessionEvents, evidence: EvidenceModel?,
    tab: Binding<ProjectWindowModel.SessionTab>, cancel: (() -> Void)?,
    phaseChanged: @escaping () -> Void
  ) {
    self.id = id
    self.evidence = evidence
    _tab = tab
    self.cancel = cancel
    self.phaseChanged = phaseChanged
    _run = State(initialValue: RunModel(sessions: events))
  }

  var body: some View {
    RunReportView(
      run: run, title: "Session", caption: id.description, onCancel: cancel,
      evidence: evidence.map { ($0, $tab) }
    )
    .task { await run.follow(id) }
    .onChange(of: run.state.phase) { phaseChanged() }
  }
}
