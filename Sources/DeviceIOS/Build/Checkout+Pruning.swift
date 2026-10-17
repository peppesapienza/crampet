import Foundation

extension Checkout {
  /// Removes the builds of the project's other checkouts that are gone or forgotten: not built for
  /// `maxAge` (by when `rootRecord` was last written, or, for a folder with none, when its lock was
  /// created; a folder with neither was never built), or whose recorded root no longer exists (a
  /// removed worktree). A checkout whose lock is held, so one being built, is left alone, as are
  /// files in `folder` that no checkout owns. Best effort: what can't be removed stays for the
  /// next build.
  func pruneOthers(unusedFor maxAge: Duration) async {
    let others = Set(folder.entryNames.compactMap { Checkout(file: $0, in: folder)?.name })
      .subtracting([name])
    for name in others.sorted() {
      let checkout = Checkout(name: name, folder: folder)
      guard checkout.isUnused(for: maxAge) else { continue }
      // Held while removing, so a build can't start in what's being removed, and checked again
      // as a build may have just finished. Taking the lock creates it if it was missing: that
      // new file says nothing about when the checkout was built.
      let hadLock = FileManager.default.fileExists(
        atPath: checkout.lock.path(percentEncoded: false))
      try? await checkout.lock.withExclusiveLockIfFree {
        guard checkout.isUnused(for: maxAge, countingLock: hadLock) else { return }
        try await BlockingWork.run(.utility) { checkout.removeEverything() }
      }
    }
  }

  /// Removes all the checkout's files, its lock last.
  private func removeEverything() {
    deleteDiscarded()
    for url in [derivedData, apps, rootRecord, failedLog, lock] {
      try? FileManager.default.removeItem(at: url)
    }
  }

  private func isUnused(for maxAge: Duration, countingLock: Bool = true) -> Bool {
    let records = countingLock ? [rootRecord, lock] : [rootRecord]
    guard let lastBuilt = records.lazy.compactMap(\.modificationDate).first,
      Duration.seconds(Date.now.timeIntervalSince(lastBuilt)) <= maxAge
    else { return true }
    let root = (try? String(contentsOf: rootRecord, encoding: .utf8)) ?? ""
    return !root.isEmpty && !FileManager.default.fileExists(atPath: root)
  }
}
