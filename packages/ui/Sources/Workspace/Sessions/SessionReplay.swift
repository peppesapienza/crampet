import CrampetEngine
import CrampetPrimitives
import Foundation

/// Serves a recorded session folder's `events.ndjson` as `Engine.events` would (D61), for
/// previews and tests. The entries are decoded with Engine's own `SessionEvent`, so a change to
/// it fails the tests until the log is recorded again (D46).
///
/// Each session is a folder under its id, as in Engine's store; an id it has no folder for fails
/// the stream with `INVALID_ARGS`, as Engine's does. A recorded log with no terminal entry is one
/// whose process died, and ends with the `abandoned` entry Engine's stream gives such a session
/// (ADR-0016), numbered after the log's and at its last entry's time.
public struct SessionReplay: SessionEvents {
  public enum Pacing: Sendable, Hashable {
    /// Every entry at once.
    case immediate
    /// Each entry after the time that passed between it and the previous one when recorded,
    /// at most `maxGap`: times are to the second, and a build takes minutes.
    case recorded(maxGap: Duration)
  }

  /// The session folders by id, each with an `events.ndjson` in it.
  private let folders: [SessionID: URL]
  private let pacing: Pacing

  public init(folders: [SessionID: URL], pacing: Pacing = .immediate) {
    self.folders = folders
    self.pacing = pacing
  }

  /// A replay of the one `folder`, as session `session`.
  public init(folder: URL, as session: SessionID = SessionID(), pacing: Pacing = .immediate) {
    self.init(folders: [session: folder], pacing: pacing)
  }

  #if DEBUG
    /// The log at `packages/ui/Fixtures/sessions/<name>/`, found from this checkout's sources: for
    /// previews and tests, so release builds carry no build machine's path.
    public static func fixtureFolder(_ name: String) -> URL {
      // …/packages/ui/Sources/Workspace/Sessions/SessionReplay.swift
      let ui = URL(filePath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
      return ui.appending(path: "Fixtures/sessions/\(name)", directoryHint: .isDirectory)
    }

    /// The fixture `name` as session `session`.
    public static func fixture(
      _ name: String, as session: SessionID = SessionID(), pacing: Pacing = .immediate
    ) -> SessionReplay {
      SessionReplay(folder: fixtureFolder(name), as: session, pacing: pacing)
    }
  #endif

  /// The log's entries from number `seq`; the stream throws `INVALID_ARGS` for a session it has
  /// no folder for and `STORAGE_FAILED` when the log can't be read, as the engine's does.
  public func events(_ session: SessionID, from seq: Int) async
    -> AsyncThrowingStream<SessionEntry, any Error>
  {
    let (stream, continuation) = AsyncThrowingStream.makeStream(of: SessionEntry.self)
    let entries: [SessionEntry]
    do {
      guard let folder = folders[session] else {
        throw CrampetError.unknownSession(session)
      }
      var recorded = try Engine.recordedEvents(inSession: folder, from: seq)
      if let end = try Engine.recordedEvents(inSession: folder).last, !end.event.isEnd,
        end.seq + 1 >= seq
      {
        recorded.append(
          SessionEntry(
            seq: end.seq + 1, at: end.at, event: .stateChanged(state: .abandoned, error: nil)))
      }
      entries = recorded
    } catch {
      continuation.finish(throwing: error)
      return stream
    }
    switch pacing {
    case .immediate:
      for entry in entries { continuation.yield(entry) }
      continuation.finish()
    case .recorded(let maxGap):
      // Pacing outlives this call: the caller reads the stream, and cancelling it stops the task.
      let task = Task {
        var previous = entries.first?.at
        for entry in entries {
          if let previous, entry.at > previous {
            let gap = Duration.seconds(entry.at.timeIntervalSince(previous))
            do { try await Task.sleep(for: min(gap, maxGap)) } catch { break }
          }
          previous = entry.at
          continuation.yield(entry)
        }
        continuation.finish()
      }
      continuation.onTermination = { _ in task.cancel() }
    }
    return stream
  }
}

extension SessionEvent {
  fileprivate var isEnd: Bool {
    if case .stateChanged(let state, _) = self { state.isTerminal } else { false }
  }
}
