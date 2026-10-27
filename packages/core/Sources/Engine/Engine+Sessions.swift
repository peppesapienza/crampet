import CrampetExecution
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation

// Past sessions: the index lists a project's, and a session's folder in the store holds its log.
// A run session is indexed once its device is ready (`runStarted`), so one that failed before that
// isn't listed. A run with `--artifacts-dir` is indexed but its log is outside the store, so it
// isn't listed either: `recordedEvents(inSession:)` reads that folder.

extension Engine {
  /// The project's sessions whose logs are in the store, newest first: those of every checkout of
  /// it, running or ended.
  ///
  /// - Parameter limit: How many runs to look at, the newest.
  /// - Throws: `STORAGE_FAILED` when the index can't be read.
  public func sessions(of project: Project, limit: Int = 100) async throws -> [SessionSummary] {
    let repository = try SQLiteRunRepository(store: index())
    let store = SessionStore(location: configuration.store)
    let runs = await Self.logged(
      try await repository.runs(in: project.id, limit: limit), in: store)
    let statuses = try await repository.statuses(in: runs.map(\.id))
    return runs.map { run in
      SessionSummary(
        run, flows: statuses[run.id, default: []].map { SessionSummary.Flow(id: $0, status: $1) })
    }
  }

  /// A past session's entries from number `seq`, read from its folder in the store. The stream
  /// follows the log while its session is still running, as when `crampet run` started it, and
  /// ends after the terminal entry, or throws `INVALID_ARGS` for a session the index doesn't know.
  func pastEvents(_ session: SessionID, from seq: Int) async
    -> AsyncThrowingStream<SessionEntry, any Error>
  {
    do {
      guard let run = try await SQLiteRunRepository(store: index()).run(inSession: session) else {
        throw CrampetError.unknownSession(session)
      }
      let folder = SessionStore(location: configuration.store).folder(
        for: session, of: run.projectID)
      let (stream, continuation) = AsyncThrowingStream.makeStream(of: SessionEntry.self)
      // The caller reads the stream after this returns, and cancelling it stops the polling.
      let task = Task {
        do {
          var next = seq
          var tail = Tail.unknown
          while true {
            let read = try await Self.read(folder, from: next, tail: tail)
            for entry in read.entries { continuation.yield(entry) }
            if read.isOver { break }
            next = read.entries.last.map { $0.seq + 1 } ?? next
            tail = .known
            try await Task.sleep(for: .milliseconds(500))
          }
          continuation.finish()
        } catch is CancellationError {
          continuation.finish()
        } catch {
          continuation.finish(throwing: error)
        }
      }
      continuation.onTermination = { _ in task.cancel() }
      return stream
    } catch {
      return AsyncThrowingStream { throw error }
    }
  }

  private enum Tail {
    /// Nothing has been read yet, so an empty read doesn't say whether the log is over.
    case unknown
    case known
  }

  @concurrent
  private static func read(_ folder: SessionFolder, from seq: Int, tail: Tail) async throws
    -> (entries: [SessionEntry], isOver: Bool)
  {
    let entries = try recordedEvents(inSession: folder.url, from: seq)
    // Without entries past `seq`, the log's last one is the only thing that says it's over.
    let last =
      if let last = entries.last {
        last
      } else if tail == .unknown {
        try recordedEvents(inSession: folder.url).last
      } else {
        nil as SessionEntry?
      }
    guard let last, case .stateChanged(let state, _) = last.event else { return (entries, false) }
    return (entries, state.isTerminal)
  }

  @concurrent
  private static func logged(_ runs: [Run], in store: SessionStore) async -> [Run] {
    runs.filter { run in
      let log = store.folder(for: run.sessionID, of: run.projectID).events
      return FileManager.default.fileExists(atPath: log.path(percentEncoded: false))
    }
  }
}

extension SessionSummary {
  fileprivate init(_ run: Run, flows: [Flow]) {
    self.init(
      id: run.sessionID, kind: .run, state: SessionState(run.status), startedAt: run.startedAt,
      endedAt: run.finishedAt, run: run.id, flows: flows)
  }
}

extension SessionState {
  /// The index only says a run is running; its log has the precise state, and the run is only
  /// recorded once its flows are about to execute.
  fileprivate init(_ status: Run.Status) {
    self =
      switch status {
      case .running: .executing
      case .completed: .completed
      case .error: .error
      case .cancelled: .cancelled
      }
  }
}

extension CrampetError {
  /// Following a session that neither the index nor the caller's folders know.
  public static func unknownSession(_ session: SessionID) -> CrampetError {
    CrampetError(
      code: .invalidArguments, message: "There's no session \(session)",
      hint: "List a project's sessions with `sessions(of:)`.")
  }
}
