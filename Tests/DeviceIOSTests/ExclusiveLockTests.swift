import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetDeviceIOS

final class ExclusiveLockTests {
  let file = FileManager.default.temporaryDirectory.appending(path: "crampet-lock-\(UUID())")

  deinit {
    try? FileManager.default.removeItem(at: file)
  }

  @Test func ifFreeDoesNotRunWhileSomeoneHoldsTheLock() async throws {
    let file = file
    let ran = try await file.withExclusiveLock {
      try await file.withExclusiveLockIfFree { true }
    }
    #expect(ran == nil)
    #expect(try await file.withExclusiveLockIfFree { true } == true, "free again once released")
  }

  @Test func waitsForTheHolder() async throws {
    let file = file
    let ran = Mutex(false)
    let waiter = Task { try await file.withExclusiveLock { ran.withLock { $0 = true } } }
    try await file.withExclusiveLock {
      try await Task.sleep(for: .milliseconds(100))
      #expect(!ran.withLock { $0 }, "the waiter doesn't run while the lock is held")
    }
    try await waiter.value
    #expect(ran.withLock { $0 })
  }

  @Test func aLockFileRemovedWhileHeldIsAnotherLock() async throws {
    let file = file
    let ran = try await file.withExclusiveLock {
      try FileManager.default.removeItem(at: file)
      return try await file.withExclusiveLockIfFree { true }
    }
    #expect(ran == true, "a new file is a new lock")
    #expect(file.exists)
  }

  @Test func aFolderThatCantBeCreatedIsACrampetError() async throws {
    try Data().write(to: file)
    let lock = file.appending(path: "inside/x.lock")
    let error = await #expect(throws: CrampetError.self) {
      try await lock.withExclusiveLock {}
    }
    #expect(error?.code == .internal)
  }
}
