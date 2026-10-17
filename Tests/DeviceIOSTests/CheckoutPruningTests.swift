import Foundation
import Testing

@testable import CrampetDeviceIOS

/// Pruning against folders in a temporary directory, no Xcode.
final class CheckoutPruningTests {
  let folder = FileManager.default.temporaryDirectory.appending(
    path: "crampet-pruning-\(UUID())", directoryHint: .isDirectory)
  let maxAge = XcodeBuildStrategy.pruneAfter

  init() throws {
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
  }

  deinit {
    try? FileManager.default.removeItem(at: folder)
  }

  /// A checkout of a project, as a build leaves it: DerivedData, lock, root record and log.
  /// Its root exists unless `rootExists` is false.
  func checkout(_ name: String, rootExists: Bool = true, builtDaysAgo days: Double = 0) throws
    -> Checkout
  {
    let root = folder.appending(path: "roots/\(name)", directoryHint: .isDirectory)
    if rootExists {
      try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }
    let checkout = Checkout(root: root, folder: folder.appending(path: "builds"))
    try FileManager.default.createDirectory(
      at: checkout.derivedData.appending(path: "Build"), withIntermediateDirectories: true)
    try Data("app".utf8).write(to: checkout.derivedData.appending(path: "Build/app"))
    try Data().write(to: checkout.lock)
    try Data("error".utf8).write(to: checkout.failedLog)
    try FileManager.default.createDirectory(
      at: checkout.apps.appending(path: "copy/App.app"), withIntermediateDirectories: true)
    checkout.recordBuild()
    try age(checkout, days: days)
    return checkout
  }

  func age(_ checkout: Checkout, days: Double) throws {
    let date = Date.now.addingTimeInterval(-days * 24 * 3600)
    for url in [checkout.rootRecord, checkout.lock] where url.exists {
      try FileManager.default.setAttributes(
        [.modificationDate: date], ofItemAtPath: url.path(percentEncoded: false))
    }
  }

  func isThere(_ checkout: Checkout) -> Bool {
    [
      checkout.derivedData, checkout.apps, checkout.lock, checkout.rootRecord, checkout.failedLog,
    ].contains { $0.exists }
  }

  func prune(keeping current: Checkout) async {
    await current.pruneOthers(unusedFor: maxAge)
  }

  @Test func removesACheckoutWhoseRootIsGone() async throws {
    let current = try checkout("main")
    let removed = try checkout("removed-worktree", rootExists: false)

    await prune(keeping: current)
    #expect(!isThere(removed), "its DerivedData, lock, root record and log")
    #expect(isThere(current))
  }

  @Test func keepsACheckoutBuiltRecentlyOnceItsRootIsThere() async throws {
    let current = try checkout("main")
    let recent = try checkout("recent", builtDaysAgo: 29)

    await prune(keeping: current)
    #expect(isThere(recent))
  }

  @Test func removesACheckoutNotBuiltForTheMaxAge() async throws {
    let current = try checkout("main")
    let forgotten = try checkout("forgotten", builtDaysAgo: 31)

    await prune(keeping: current)
    #expect(!isThere(forgotten))
    #expect(isThere(current))
  }

  @Test func neverRemovesTheCheckoutJustBuilt() async throws {
    let current = try checkout("main", rootExists: false, builtDaysAgo: 90)

    await prune(keeping: current)
    #expect(isThere(current))
  }

  @Test func ageOfAFolderWithoutARootRecordIsItsLocks() async throws {
    let current = try checkout("main")
    let old = try checkout("old", builtDaysAgo: 31)
    let young = try checkout("young", builtDaysAgo: 1)
    for checkout in [old, young] {
      try FileManager.default.removeItem(at: checkout.rootRecord)
    }

    await prune(keeping: current)
    #expect(!isThere(old))
    #expect(isThere(young))
  }

  @Test func leavesACheckoutThatIsBeingBuilt() async throws {
    let current = try checkout("main")
    let building = try checkout("building", rootExists: false)

    try await building.lock.withExclusiveLock {
      await prune(keeping: current)
      #expect(isThere(building))
    }

    await prune(keeping: current)
    #expect(!isThere(building))
  }

  @Test func removesWhatAGoneCheckoutDiscardedAndLeavesTheCurrentOnes() async throws {
    let current = try checkout("main")
    let gone = try checkout("gone", rootExists: false)
    for checkout in [current, gone] {
      try FileManager.default.createDirectory(
        at: checkout.derivedData, withIntermediateDirectories: true)
      checkout.discardDerivedData()
    }
    func discarded(_ checkout: Checkout) -> [String] {
      checkout.folder.entryNames.filter { $0.hasPrefix(checkout.discardedPrefix) }
    }
    #expect(discarded(current).count == 1)
    #expect(discarded(gone).count == 1)

    await prune(keeping: current)
    #expect(discarded(gone).isEmpty)
    #expect(discarded(current).count == 1, "the current one's is its own build's to delete")
  }

  @Test func leavesFilesThatAreNotACheckouts() async throws {
    let current = try checkout("main")
    let builds = folder.appending(path: "builds")
    let others = ["notes.txt", "0123456789abcdef.txt", "xyz.lock", "0123456789abcde.lock"]
    for other in others {
      try Data().write(to: builds.appending(path: other))
    }
    try FileManager.default.createDirectory(
      at: builds.appending(path: "Caches"), withIntermediateDirectories: true)

    await prune(keeping: current)
    for other in others + ["Caches"] {
      #expect(builds.appending(path: other).exists, "\(other)")
    }
  }

  @Test func prunesALeftoverWithNeitherRootRecordNorLockAndDoesNotKeepItByItsNewLock() async throws
  {
    let current = try checkout("main")
    let leftover = try checkout("leftover", builtDaysAgo: 40)
    for url in [leftover.rootRecord, leftover.lock] {
      try FileManager.default.removeItem(at: url)
    }

    await prune(keeping: current)
    #expect(!isThere(leftover), "the lock pruning takes isn't a build")
  }

  @Test func prunesLeftoversWhoseDerivedDataIsAlreadyGone() async throws {
    let current = try checkout("main")
    let half = try checkout("half", rootExists: false)
    try FileManager.default.removeItem(at: half.derivedData)

    await prune(keeping: current)
    #expect(!isThere(half))
  }

  @Test func aBuildRecordsItsRootAndRefreshesWhenItWasBuilt() throws {
    let root = folder.appending(path: "roots/main", directoryHint: .isDirectory)
    let current = try checkout("main", builtDaysAgo: 10)
    let before = try #require(current.rootRecord.modificationDate)

    current.recordBuild()

    let recorded = try String(contentsOf: current.rootRecord, encoding: .utf8)
    #expect(
      recorded + "/" == root.resolvingSymlinksInPath().path(percentEncoded: false),
      "resolved, with no trailing slash")
    let after = try #require(current.rootRecord.modificationDate)
    #expect(after.timeIntervalSince(before) > 9 * 24 * 3600)
  }
}
