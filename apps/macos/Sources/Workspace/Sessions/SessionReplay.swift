import CrampetEngine
import CrampetPersistence
import CrampetPrimitives
import Foundation

/// Serves a recorded session folder's `events.ndjson` as `Engine.events` would (D61), for
/// previews and tests. The entries are decoded with Engine's own `SessionEvent`, so a change to
/// it fails the tests until the log is recorded again (D46).
///
/// It serves its one folder for any session id.
public struct SessionReplay: SessionEvents {
  public enum Pacing: Sendable, Hashable {
    /// Every entry at once.
    case immediate
    /// Each entry after the time that passed between it and the previous one when recorded,
    /// at most `maxGap`: times are to the second, and a build takes minutes.
    case recorded(maxGap: Duration)
  }

  public let folder: URL
  private let pacing: Pacing

  /// - Parameter folder: a session folder, with an `events.ndjson` in it.
  public init(folder: URL, pacing: Pacing = .immediate) {
    self.folder = folder
    self.pacing = pacing
  }

  #if DEBUG
    /// The log at `apps/macos/Fixtures/sessions/<name>/`, found from this checkout's sources: for
    /// previews and tests, so release builds carry no build machine's path.
    public static func fixture(_ name: String, pacing: Pacing = .immediate) -> SessionReplay {
      // Not a default argument: that would be the caller's file.
      // …/apps/macos/Sources/Workspace/Sessions/SessionReplay.swift
      let macos = URL(filePath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
      return SessionReplay(
        folder: macos.appending(path: "Fixtures/sessions/\(name)", directoryHint: .isDirectory),
        pacing: pacing)
    }
  #endif

  /// The log's entries from number `seq`; the stream throws `STORAGE_FAILED` when it can't be
  /// read, as the engine's does.
  public func events(_ session: SessionID, from seq: Int) async
    -> AsyncThrowingStream<SessionEntry, any Error>
  {
    let (stream, continuation) = AsyncThrowingStream.makeStream(of: SessionEntry.self)
    let entries: [SessionEntry]
    do {
      entries = try EventLog<SessionEvent>.entries(
        at: SessionFolder(url: folder).events, from: seq)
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
