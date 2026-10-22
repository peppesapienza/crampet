import CrampetPrimitives
import Foundation
import Observation

/// A session folder opened from disk, its run replayed as it was recorded: Debug ▸ Open Session
/// Log… (#39), for a log Engine doesn't list, such as a copied one.
@MainActor @Observable
public final class RecordedSessionModel {
  /// The session folder, which holds the `events.ndjson`.
  public let folder: URL
  public let run: RunModel
  @ObservationIgnored private let session = SessionID()

  /// - Parameter location: a session folder, or a file in one (its `events.ndjson`).
  public init(location: URL) {
    let isFolder = (try? location.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? true
    folder = isFolder ? location : location.deletingLastPathComponent()
    run = RunModel(
      sessions: SessionReplay(
        folder: folder, as: session, pacing: .recorded(maxGap: .milliseconds(150))))
  }

  public var name: String { folder.lastPathComponent }

  public func replay() async {
    await run.follow(session)
  }
}
