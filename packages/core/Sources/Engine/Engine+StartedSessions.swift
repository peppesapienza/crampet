import CrampetPersistence
import CrampetPrimitives

extension Engine {
  /// The sessions this engine started: a running one for `events`, `cancel` and `screenFrames`,
  /// an ended one by its folder only, so the session and the secret values its log redacted are
  /// let go (#121) while `events` can still replay it when the index doesn't know it.
  struct StartedSessions {
    enum Entry {
      case running(LiveSession)
      case ended(SessionFolder)
    }

    /// Older ended sessions are still found through the index, unless it never had them (a
    /// failed build).
    static let endedLimit = 256

    private var entries: [SessionID: Entry] = [:]
    /// The ended ones, oldest first.
    private var ended: [SessionID] = []

    subscript(id: SessionID) -> Entry? { entries[id] }

    func running(_ id: SessionID) -> LiveSession? {
      if case .running(let session) = entries[id] { session } else { nil }
    }

    var isRunningAny: Bool {
      entries.values.contains { if case .running = $0 { true } else { false } }
    }

    var endedCount: Int { ended.count }

    mutating func start(_ session: LiveSession) {
      entries[session.id] = .running(session)
    }

    mutating func end(_ session: LiveSession) {
      entries[session.id] = .ended(session.folder)
      ended.append(session.id)
      if ended.count > Self.endedLimit { entries[ended.removeFirst()] = nil }
    }
  }
}
