import CrampetExecution
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation

// Past sessions: the index lists a project's, and a session's folder in the store holds its log.
// A run session is indexed once its device is ready (`runStarted`), so one that failed before that
// isn't listed. A run with `--artifacts-dir` is indexed but its log is outside the store, so it
// isn't listed either: `recordedEvents(inSession:)` reads that folder. A session whose process
// died leaves no terminal entry; its writer's lock tells (ADR-0016), and it is `abandoned` here
// without anything written to its log or the index.

extension Engine {
  /// The project's sessions whose logs are in the store, newest first: those of every checkout of
  /// it, running, ended or abandoned (its process died without recording an end).
  ///
  /// - Parameter limit: How many runs to look at, the newest.
  /// - Throws: `STORAGE_FAILED` when the index can't be read.
  public func sessions(of project: Project, limit: Int = 100) async throws -> [SessionSummary] {
    let repository = try SQLiteRunRepository(store: index())
    let store = SessionStore(location: configuration.store)
    var runs = await Self.logged(try await repository.runs(in: project.id, limit: limit), in: store)
    var lost = await Self.lost(among: runs, in: store, at: adapters.now())
    if !lost.isEmpty {
      // A session lets go of its lock after it records its end, so one that ended since the first
      // read isn't lost.
      runs = await Self.logged(try await repository.runs(in: project.id, limit: limit), in: store)
      lost = lost.filter { id, _ in runs.contains { $0.sessionID == id && $0.status == .running } }
    }
    let statuses = try await repository.statuses(in: runs.map(\.id))
    return runs.map { run in
      SessionSummary(
        run, flows: statuses[run.id, default: []].map { SessionSummary.Flow(id: $0, status: $1) },
        lostAt: lost[run.sessionID])
    }
  }

  /// A past session's entries from number `seq`, read from its folder in the store. The stream
  /// follows the log while its session is still running, as when `crampet run` started it, and
  /// ends after the terminal entry, or throws `INVALID_ARGS` for a session the index doesn't know.
  /// A session whose process died ends it with a `stateChanged(abandoned)` entry numbered after
  /// the log's last, which is not in the log.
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
            let read = try await Self.read(folder, from: next, tail: tail, at: adapters.now())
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
  private static func read(_ folder: SessionFolder, from seq: Int, tail: Tail, at now: Date)
    async throws -> (entries: [SessionEntry], isOver: Bool)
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
    if let last, last.isEnd { return (entries, true) }
    // Nothing new and no end: the log is over if its writer is gone.
    guard entries.isEmpty, case .abandoned(let lastWrite) = SessionLiveness(of: folder, at: now)
    else { return (entries, false) }
    // The writer lets go of its lock after it records its end: look once more.
    let rest = try recordedEvents(inSession: folder.url, from: seq)
    guard rest.isEmpty else { return (rest, rest.last?.isEnd ?? false) }
    let lost = SessionEntry(
      seq: (last?.seq ?? seq - 1) + 1, at: lastWrite,
      event: .stateChanged(state: .abandoned, error: nil))
    return ([lost], true)
  }

  /// The sessions of `runs` that the index says are running and whose writer is gone, each with
  /// when its log was last written to.
  @concurrent
  private static func lost(among runs: [Run], in store: SessionStore, at now: Date) async
    -> [SessionID: Date]
  {
    var lost: [SessionID: Date] = [:]
    for run in runs where run.status == .running {
      let folder = store.folder(for: run.sessionID, of: run.projectID)
      if case .abandoned(let lastWrite) = SessionLiveness(of: folder, at: now) {
        lost[run.sessionID] = lastWrite
      }
    }
    return lost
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
  /// - Parameter lostAt: when the log of a session whose writer is gone was last written to.
  fileprivate init(_ run: Run, flows: [Flow], lostAt: Date?) {
    self.init(
      id: run.sessionID, kind: .run, state: lostAt == nil ? SessionState(run.status) : .abandoned,
      startedAt: run.startedAt, endedAt: run.finishedAt ?? lostAt, run: run.id, flows: flows)
  }
}

extension SessionEntry {
  /// Whether it records the session's end.
  fileprivate var isEnd: Bool {
    if case .stateChanged(let state, _) = event { state.isTerminal } else { false }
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
