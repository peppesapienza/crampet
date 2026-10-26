import CrampetEngine
import CrampetPrimitives
import CrampetProjects
import Observation

/// The sidebar's Sessions section: the open project's sessions, newest first. The view asks for
/// a new read when the window comes back to the front, as runs also start from the CLI.
@MainActor @Observable
public final class SessionListModel {
  public private(set) var sessions: [SessionSummary] = []
  /// Why the last read failed; the list keeps what it had.
  public private(set) var failure: CrampetError?

  @ObservationIgnored private let listing: any SessionListing
  @ObservationIgnored private var project: Project?
  /// The latest read asked for: a slower, earlier one doesn't overwrite it.
  @ObservationIgnored private var generation = 0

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
    generation += 1
    let mine = generation
    do {
      let listed = try await listing.sessions(of: project, limit: 100)
      guard mine == generation else { return }
      failure = nil
      // An unchanged list isn't assigned, so the sidebar isn't redrawn for nothing.
      if listed != sessions { sessions = listed }
    } catch is CancellationError {
    } catch {
      guard mine == generation else { return }
      failure = CrampetError(wrapping: error)
    }
  }
}
