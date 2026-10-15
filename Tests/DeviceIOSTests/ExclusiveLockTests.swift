import Foundation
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
    let ran = Flag()
    let waiter = Task { try await file.withExclusiveLock { await ran.set() } }
    try await file.withExclusiveLock {
      try await Task.sleep(for: .milliseconds(200))
      #expect(await !ran.isSet, "the waiter doesn't run while the lock is held")
    }
    try await waiter.value
    #expect(await ran.isSet)
  }

  @Test func aLockFileRemovedWhileHeldIsAnotherLock() async throws {
    let file = file
    let ran = try await file.withExclusiveLock {
      // What pruning does: remove the lock file while holding it.
      try FileManager.default.removeItem(at: file)
      return try await file.withExclusiveLockIfFree { true }
    }
    #expect(ran == true, "a new file is a new lock")
    #expect(FileManager.default.fileExists(atPath: file.path(percentEncoded: false)))
  }
}

private actor Flag {
  private(set) var isSet = false

  func set() {
    isSet = true
  }
}
