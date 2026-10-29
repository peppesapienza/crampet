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
      #expect(await settledProbe(at: url) == .free)
    }
  }

  @Test func droppingTheLockLetsGo() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "session.lock")
      var lock: SessionLock? = try SessionLock(at: url)
      #expect(lock != nil && SessionLock.probe(at: url) == .held)

      lock = nil

      #expect(await settledProbe(at: url) == .free)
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
      #expect(await settledProbe(at: url) == .free)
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

      #expect(await settledProbe(at: url) == .free)
    }
  }

  @Test func aLockFileItCantOpenIsUnreadableNotMissing() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "session.lock")
      try SessionLock(at: url).release()
      let path = url.path(percentEncoded: false)
      try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: path)
      defer {
        try? FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: path)
      }

      // Root opens anything.
      #expect(SessionLock.probe(at: url) == (getuid() == 0 ? .free : .unreadable))
    }
  }
}
