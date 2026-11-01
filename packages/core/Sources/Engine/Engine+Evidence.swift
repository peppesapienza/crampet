import CrampetDevice
import CrampetExecution
import CrampetPersistence
import CrampetPrimitives
import Foundation

// A session's evidence, read from its folder (D26, D30): what the app lists, previews and compares.
// The files are named by `EvidenceFile.Name`; Engine only finds the folder and reads it, so the
// app never imports Persistence (ADR-0015).

/// The files in a session's `artifacts/`, sorted by path, so a flow's come in run order.
public struct SessionEvidence: Sendable, Hashable {
  public struct File: Sendable, Hashable, Identifiable {
    /// Under `artifacts/`: `auth.login/004-s1~s3.png`, or `driver.log`.
    public let path: String
    public let bytes: Int
    /// For Quick Look, Finder and reading it.
    public let url: URL

    public var id: String { path }

    public init(path: String, bytes: Int, url: URL) {
      self.path = path
      self.bytes = bytes
      self.url = url
    }
  }

  public let files: [File]

  public init(files: [File]) {
    self.files = files
  }

  init(_ folder: SessionFolder) throws {
    files = try folder.artifactFiles().map {
      File(path: $0.path, bytes: $0.bytes, url: folder.artifacts.appending(path: $0.path))
    }
  }
}

/// The same step's evidence in the flow's last passing run: what triage compares a failure with
/// (07-healing).
public struct LastGreenEvidence: Sendable, Hashable {
  public let run: RunID
  public let session: SessionID
  public let finishedAt: Date
  /// The step's snapshot in that run.
  public let snapshot: SessionEvidence.File

  public init(run: RunID, session: SessionID, finishedAt: Date, snapshot: SessionEvidence.File) {
    self.run = run
    self.session = session
    self.finishedAt = finishedAt
    self.snapshot = snapshot
  }
}

extension Engine {
  /// The evidence `session` has written so far: one this engine runs, or a past one of the index.
  /// A flow's files are written when it finishes.
  ///
  /// - Throws: `INVALID_ARGS` for a session neither knows; `STORAGE_FAILED` when its folder or the
  ///   index can't be read.
  public func evidence(of session: SessionID) async throws -> SessionEvidence {
    try SessionEvidence(await folder(of: session))
  }

  /// A snapshot a run wrote as evidence (`.snapshot.json`), secrets already redacted (D26).
  ///
  /// - Throws: `STORAGE_FAILED` when it can't be read or isn't a snapshot.
  public static func snapshot(at url: URL) throws -> Snapshot {
    try SessionFolder.snapshot(at: url)
  }

  /// The snapshot of `step` of `flow` in the project's last run that passed the flow before
  /// `session`'s started; `nil` when none did, or that run's folder lacks the file.
  /// A step is found by its path, not its position, which moves when steps are added before it.
  ///
  /// - Parameter session: the session whose failure is compared; it names the project.
  /// - Throws: `INVALID_ARGS` for a session the index doesn't know; `STORAGE_FAILED` when the index
  ///   or a folder can't be read.
  public func lastGreenEvidence(
    of flow: FlowID, at step: StepPath, comparedWith session: SessionID
  ) async throws -> LastGreenEvidence? {
    let repository = try SQLiteRunRepository(store: index())
    guard let failing = try await repository.run(inSession: session) else {
      throw CrampetError.unknownSession(session)
    }
    // The compared run's own result can carry its start time on a coarse clock: skip it.
    guard
      let result = try await repository.history(
        of: flow, in: failing.projectID, status: .passed, finishedBy: failing.startedAt, limit: 2
      ).first(where: { $0.runID != failing.id }),
      let run = try await repository.run(result.runID)
    else { return nil }
    let folder = SessionStore(location: configuration.store).folder(
      for: run.sessionID, of: run.projectID)
    // The flow passed on its last attempt, when it was retried.
    let snapshots = try SessionEvidence(folder).files.compactMap {
      file -> (file: SessionEvidence.File, attempt: Int)? in
      guard let name = EvidenceFile.Name(path: file.path), name.flowID == flow,
        name.step == step, name.format == .snapshot
      else { return nil }
      return (file, name.attempt)
    }
    let file = snapshots.max { $0.attempt < $1.attempt }?.file
    return file.map {
      LastGreenEvidence(
        run: run.id, session: run.sessionID, finishedAt: result.finishedAt, snapshot: $0)
    }
  }

  /// The folder of a session this engine started, else of one the index knows.
  func folder(of session: SessionID) async throws -> SessionFolder {
    if let running = sessions[session] { return running.folder }
    if let ended = endedSessions[session] { return ended }
    return try await indexedFolder(of: session)
  }

  /// The folder of a session the index knows.
  ///
  /// - Throws: `INVALID_ARGS` for a session it doesn't.
  func indexedFolder(of session: SessionID) async throws -> SessionFolder {
    guard let run = try await SQLiteRunRepository(store: index()).run(inSession: session) else {
      throw CrampetError.unknownSession(session)
    }
    return SessionStore(location: configuration.store).folder(for: session, of: run.projectID)
  }
}
