import CrampetExecution
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation

// Past sessions: the index lists a project's, and a session's folder in the store holds its log.
// A run session is indexed once its device is ready (`runStarted`), so one that failed before
// that, or ran with `--artifacts-dir`, isn't listed and can't be followed by id.

extension Engine {
  /// The project's sessions, newest first: those of every checkout of it, running or ended.
  ///
  /// - Parameter limit: How many to list, the newest.
  /// - Throws: `STORAGE_FAILED` when the index can't be read.
  public func sessions(of project: Project, limit: Int = 100) async throws -> [SessionSummary] {
    try await SQLiteRunRepository(store: index()).runs(in: project.id, limit: limit).map(
      SessionSummary.init)
  }

  /// A past session's entries from number `seq`, read from its folder in the store: a stream that
  /// ends after the last one, or throws `INVALID_ARGS` for a session the index doesn't know.
  func pastEvents(_ session: SessionID, from seq: Int) async
    -> AsyncThrowingStream<SessionEntry, any Error>
  {
    do {
      guard let run = try await SQLiteRunRepository(store: index()).run(inSession: session) else {
        throw CrampetError.unknownSession(session)
      }
      let folder = SessionStore(location: configuration.store).folder(
        for: session, of: run.projectID)
      let entries = try await Self.read(folder, from: seq)
      return AsyncThrowingStream { continuation in
        for entry in entries { continuation.yield(entry) }
        continuation.finish()
      }
    } catch {
      return AsyncThrowingStream { throw error }
    }
  }

  @concurrent
  private static func read(_ folder: SessionFolder, from seq: Int) async throws -> [SessionEntry] {
    try recordedEvents(inSession: folder.url, from: seq)
  }
}

extension SessionSummary {
  fileprivate init(_ run: Run) {
    self.init(
      id: run.sessionID, kind: .run, state: SessionState(run.status), startedAt: run.startedAt,
      endedAt: run.finishedAt, run: run.id)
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
