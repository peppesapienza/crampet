import CrampetPrimitives
import Foundation

/// Where sessions keep their event log and evidence (docs/02-architecture.md §5):
/// `projects/<projectId>/sessions/<sessionId>/` under the store's location, or
/// `<directory>/<sessionId>/` when `--artifacts-dir` redirects them (CI uploads that directory).
public struct SessionStore: Sendable, Hashable {
  private enum Layout: Hashable {
    /// The machine's store: `~/Library/Application Support/Crampet`.
    case store(URL)
    /// A directory of sessions, whatever their project.
    case redirected(URL)
  }

  private let layout: Layout

  /// Sessions under the store at `location`, which also holds `crampet.sqlite`.
  public init(location: URL) {
    layout = .store(location)
  }

  /// Sessions directly in `directory`, for `--artifacts-dir`.
  public init(redirectedTo directory: URL) {
    layout = .redirected(directory)
  }

  /// The folder of `session`, a session of `project`. Nothing is created until it's written to.
  public func folder(for session: SessionID, of project: ProjectID) -> SessionFolder {
    let parent =
      switch layout {
      case .store(let location):
        location.appending(path: "projects").appending(path: project.rawValue)
          .appending(path: "sessions")
      case .redirected(let directory): directory
      }
    return SessionFolder(
      url: parent.appending(path: session.description, directoryHint: .isDirectory))
  }
}

/// One session's folder: its event log and its `artifacts/`.
public struct SessionFolder: Sendable, Hashable {
  public let url: URL

  public init(url: URL) {
    self.url = url
  }

  /// The append-only event log, the source of truth for the session (`EventLog`).
  public var events: URL { url.appending(path: "events.ndjson") }

  /// Screenshots, snapshots, crash reports and other evidence, named by D30 for a run.
  public var artifacts: URL { url.appending(path: "artifacts", directoryHint: .isDirectory) }
}
