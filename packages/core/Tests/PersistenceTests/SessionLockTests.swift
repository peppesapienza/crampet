import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetPersistence

struct SessionLockTests {
  @Test func aHeldLockIsHeldAndAReleasedOneFree() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "session/session.lock")

      let lock = try SessionLock(at: url)
      #expect(SessionLock.probe(at: url) == .held)

      lock.release()
      #expect(SessionLock.probe(at: url) == .free)
    }
  }

  @Test func droppingTheLockLetsGo() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "session.lock")
      var lock: SessionLock? = try SessionLock(at: url)
      #expect(SessionLock.probe(at: url) == .held)

      lock = nil

      #expect(lock == nil)
      #expect(SessionLock.probe(at: url) == .free)
    }
  }

  @Test func releasingTwiceChangesNothing() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "session.lock")
      let lock = try SessionLock(at: url)
      lock.release()
      let next = try SessionLock(at: url)

      lock.release()

      #expect(SessionLock.probe(at: url) == .held)
      next.release()
    }
  }

  @Test func withoutALockFileTheLockIsUnknown() async throws {
    try await withTemporaryFolder { folder in
      #expect(SessionLock.probe(at: folder.appending(path: "session.lock")) == .unknown)
    }
  }

  @Test func probingDoesNotTakeTheLockFromItsWriter() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "session.lock")
      let lock = try SessionLock(at: url)

      for _ in 0..<3 { #expect(SessionLock.probe(at: url) == .held) }

      lock.release()
      // A probe of a free lock mustn't keep it either.
      #expect(SessionLock.probe(at: url) == .free)
      let next = try SessionLock(at: url)
      next.release()
    }
  }

  @Test func aSessionHasOneWriter() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "session.lock")
      let lock = try SessionLock(at: url)

      let error = #expect(throws: CrampetError.self) { try SessionLock(at: url) }

      #expect(error?.code == .storageFailed)
      #expect(error?.message.contains("another process holds it") == true)
      lock.release()
    }
  }

  /// The processes a session starts mustn't keep its lock when its own process dies.
  @Test func aChildProcessDoesNotInheritTheLock() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "session.lock")
      let lock = try SessionLock(at: url)
      let child = Process()
      child.executableURL = URL(filePath: "/bin/sleep")
      child.arguments = ["30"]
      try child.run()
      defer { child.terminate() }

      lock.release()

      #expect(SessionLock.probe(at: url) == .free)
    }
  }

  @Test func theLockFileSitsBesideTheLog() {
    let folder = SessionFolder(url: URL(filePath: "/store/sessions/abc/", directoryHint: .isDirectory))

    #expect(folder.lock.path() == "/store/sessions/abc/session.lock")
  }
}
