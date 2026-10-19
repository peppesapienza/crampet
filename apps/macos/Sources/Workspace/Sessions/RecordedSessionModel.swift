import CrampetPrimitives
import Foundation
import Observation

/// A session folder opened from disk, its run replayed as it was recorded: how the app reopens a
/// session from its event log (#39) until Engine lists a checkout's sessions.
@MainActor @Observable
public final class RecordedSessionModel {
  /// The session folder, which holds the `events.ndjson`.
  public let folder: URL
  public let run: RunModel
  // A replay serves its one folder for any id.
  @ObservationIgnored private let session = SessionID()

  /// - Parameter location: a session folder, or the `events.ndjson` in one.
  public init(location: URL, pacing: SessionReplay.Pacing = .recorded(maxGap: .milliseconds(150))) {
    folder =
      if location.lastPathComponent == "events.ndjson" {
        location.deletingLastPathComponent()
      } else {
        location
      }
    run = RunModel(sessions: SessionReplay(folder: folder, pacing: pacing))
  }

  public var name: String { folder.lastPathComponent }

  public func replay() async {
    await run.follow(session)
  }
}
