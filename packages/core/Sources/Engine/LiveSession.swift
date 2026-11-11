import CrampetDevice
import CrampetExecution
import CrampetPersistence
import CrampetPrimitives
import Foundation

/// A session this engine runs, a run or an authoring one: its event log and its followers. Every
/// event is appended to `events.ndjson`, then handed to each live stream. A stream replays the
/// file from where it asks, then follows, and ends once the session has: after its terminal state
/// change, and a run's index written.
///
/// One writer: the session's pipeline records its events one after another, then calls `end`.
actor LiveSession {
  nonisolated let id: SessionID
  nonisolated let folder: SessionFolder
  private let log: EventLog<SessionEvent>
  /// Held until `end`, so a reader can tell this session from one whose process died (ADR-0016).
  private let lock: SessionLock
  /// `nil` once the session has ended.
  private var followers: [UUID: Follower]? = [:]
  private var task: Task<Void, Never>?
  private var device = DeviceState.pending

  /// Where the session's driver is, for `Engine.screenFrames`.
  private enum DeviceState {
    case pending
    case up(any UIDriver)
    case stopped
  }

  private struct Follower {
    let continuation: AsyncThrowingStream<SessionEntry, any Error>.Continuation
    /// The number of the next entry it wants: one it already has isn't sent again.
    var next: Int
  }

  /// Takes the session's lock, then opens its log, redacting `secrets`' values from every event
  /// (D43).
  ///
  /// - Throws: `STORAGE_FAILED` when the lock or the log can't be created.
  init(id: SessionID, folder: SessionFolder, secrets: [String: String]) throws {
    self.id = id
    self.folder = folder
    lock = try SessionLock(at: folder.lock)
    log = try EventLog(at: folder.events, redacting: secrets)
  }

  /// Appends `event` and hands the entry to the followers.
  ///
  /// - Throws: `STORAGE_FAILED` when the log can't be written.
  @discardableResult
  /// Writes a run's evidence to the session's folder and logs each file (D30).
  func recordEvidence(of result: RunResult) async throws {
    let evidence = result.evidenceFiles
    try folder.write(evidence)
    for file in evidence { try await record(.artifactCreated(path: file.path)) }
  }

  func record(_ event: SessionEvent) async throws -> SessionEntry {
    let entry = try await log.append(event)
    for (id, follower) in followers ?? [:] where entry.seq >= follower.next {
      follower.continuation.yield(entry)
      followers?[id]?.next = entry.seq + 1
    }
    return entry
  }

  /// Closes the log, lets go of the lock, then ends the followers' streams, with `error` when the
  /// end couldn't be recorded. A stream that has ended means the lock is free, and the end is on
  /// disk before the lock is (ADR-0016).
  func end(_ error: (any Error)? = nil) async {
    let ending = followers ?? [:]
    followers = nil
    // A failed sync can lose only what a power cut would.
    try? await log.close()
    lock.release()
    for follower in ending.values { follower.continuation.finish(throwing: error) }
  }

  /// The session's entries from number `seq` on: those in the log now, then each one as it's
  /// recorded, until the terminal one.
  func events(from seq: Int) -> AsyncThrowingStream<SessionEntry, any Error> {
    let (stream, continuation) = AsyncThrowingStream.makeStream(of: SessionEntry.self)
    let logged: [SessionEntry]
    do {
      logged = try EventLog<SessionEvent>.entries(at: folder.events, from: seq)
    } catch {
      continuation.finish(throwing: error)
      return stream
    }
    for entry in logged { continuation.yield(entry) }
    // `record` may be between appending an entry and handing it out: the file has it, and
    // `next` keeps it from being sent twice. An ended session has all its entries in the file.
    guard followers != nil else {
      continuation.finish()
      return stream
    }
    let id = UUID()
    followers?[id] = Follower(
      continuation: continuation, next: max(seq, (logged.last?.seq ?? 0) + 1))
    continuation.onTermination = { _ in
      // `onTermination` is synchronous; the follower is removed on the actor once it can be.
      Task { await self.unfollow(id) }
    }
    return stream
  }

  private func unfollow(_ id: UUID) {
    followers?[id] = nil
  }

  func deviceUp(_ driver: any UIDriver) {
    device = .up(driver)
  }

  func deviceStopped() {
    device = .stopped
  }

  /// The session's driver once it is up, waiting for it; `nil` if it stopped or the session ended
  /// without it.
  func waitForDevice() async throws -> (any UIDriver)? {
    // The pipeline reports progress only through the log; one poll loop here is cheaper than a
    // list of waiters for the one caller that needs the device before it exists.
    while case .pending = device, followers != nil {
      try await Task.sleep(for: .milliseconds(200))
    }
    if case .up(let driver) = device { return driver }
    return nil
  }

  /// Runs `pipeline` as the session's work, which `cancel` stops.
  func start(_ pipeline: @escaping @Sendable () async -> Void) {
    // The session outlives `startRun` and `startAuthoring`, which return as soon as it's started:
    // the caller follows it with `events` and stops it with `cancel`.
    task = Task { await pipeline() }
  }

  /// Cancels the session's work and returns once it has ended: its driver stopped, its terminal
  /// event recorded.
  func cancel() async {
    task?.cancel()
    await task?.value
  }
}
