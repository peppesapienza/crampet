import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// A recorded session's run, replayed from its event log into `RunViewState`: the Debug menu's
/// Open Session Log… (#39), kept for a log Engine doesn't list; listed sessions open in the window.
public struct RecordedSessionView: View {
  public static let windowID = "recorded-session"

  @State private var model: RecordedSessionModel

  /// - Parameter location: a session folder, or the `events.ndjson` in one.
  public init(location: URL) {
    _model = State(initialValue: RecordedSessionModel(location: location))
  }

  public var body: some View {
    RunReportView(
      run: model.run, title: model.name, caption: model.folder.path(percentEncoded: false)
    )
    .navigationTitle(model.name)
    .navigationSubtitle("Recorded Session")
    .task { await model.replay() }
  }
}

#if DEBUG
  #Preview("Fixture flows, dark") {
    RecordedSessionView(location: SessionReplay.fixtureFolder("fixture-flows"))
      .preferredColorScheme(.dark)
  }

  #Preview("Fixture flows, light") {
    RecordedSessionView(location: SessionReplay.fixtureFolder("fixture-flows"))
      .preferredColorScheme(.light)
  }
#endif
