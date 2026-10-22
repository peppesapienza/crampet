import CrampetEngine
import CrampetProjects
import Observation

/// The sidebar's Sessions section: the open project's sessions, newest first, read again whenever
/// the view asks, as new ones start from the CLI as well.
@MainActor @Observable
public final class SessionListModel {
  public private(set) var sessions: [SessionSummary] = []

  @ObservationIgnored private let listing: any SessionListing
  @ObservationIgnored private var project: Project?

  public init(listing: some SessionListing) {
    self.listing = listing
  }

  /// Lists the sessions of `project`, which later `refresh` calls list again.
  public func open(_ project: Project) async {
    if self.project?.id != project.id { sessions = [] }
    self.project = project
    await refresh()
  }

  public func refresh() async {
    guard let project else { return }
    // A failed read keeps the list as it was.
    guard let listed = try? await listing.sessions(of: project, limit: 100) else { return }
    // An unchanged list isn't assigned, so the sidebar isn't redrawn on every navigation.
    if listed != sessions { sessions = listed }
  }
}
