import Foundation

extension Checkout {
  /// Removes the builds of the project's other checkouts that are gone or forgotten.
  ///
  /// A checkout is pruned when it hasn't been built for `maxAge` (by when `rootRecord` was last
  /// written, or, for a folder that has none, when its lock was created), or when its recorded
  /// root no longer exists (a removed worktree). A checkout whose lock is held, so one being
  /// built, is left alone, as are files in `folder` that no checkout owns. Best effort: what
  /// can't be removed stays for the next build to try. Deleting runs on `BlockingWork`.
  ///
  /// - Parameters:
  ///   - folder: the project's folder in the builds root.
  ///   - keeping: the checkout just built, never pruned.
  static func prune(in folder: URL, keeping current: Checkout, unusedFor maxAge: Duration) async {
    let names = Set(folder.entryNames.compactMap(Self.checkoutName)).subtracting([current.name])
    for name in names.sorted() {
      let checkout = Checkout(name: name, folder: folder)
      guard checkout.isUnused(for: maxAge) else { continue }
      // Held while removing, so a build can't start in what's being removed, and checked again
      // as a build may have just finished.
      try? await checkout.lock.withExclusiveLockIfFree {
        guard checkout.isUnused(for: maxAge) else { return }
        // Deleting a DerivedData takes seconds: not on the cooperative pool.
        try await BlockingWork.run { checkout.removeEverything() }
      }
    }
  }

  /// The checkout a file in a project's folder belongs to, if it's one of ours: its DerivedData,
  /// lock, root record, log, or a DerivedData moved aside.
  private static func checkoutName(of file: String) -> String? {
    let name = String(file.prefix(nameLength))
    let rest = String(file.dropFirst(nameLength))
    let isOurs =
      rest.isEmpty || [lockSuffix, rootSuffix, failedLogSuffix].contains(rest)
      || rest.hasPrefix(discardedInfix)
    return name.count == nameLength && name.allSatisfy(\.isHexDigit) && isOurs ? name : nil
  }

  /// Removes all the checkout's files, its lock last.
  private func removeEverything() {
    deleteDiscarded()
    for url in [derivedData, rootRecord, failedLog, lock] {
      try? FileManager.default.removeItem(at: url)
    }
  }

  /// Whether the checkout hasn't been built for `maxAge`, or its root is gone.
  private func isUnused(for maxAge: Duration) -> Bool {
    guard let lastBuilt = [rootRecord, lock].lazy.compactMap(\.modificationDate).first,
      Duration.seconds(Date.now.timeIntervalSince(lastBuilt)) <= maxAge
    else { return true }
    let root = (try? String(contentsOf: rootRecord, encoding: .utf8)) ?? ""
    return !root.isEmpty && !FileManager.default.fileExists(atPath: root)
  }
}
