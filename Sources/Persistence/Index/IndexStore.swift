import CrampetPrimitives
import Foundation
import GRDB

/// `crampet.sqlite`: the index of projects, runs, their results and the flow versions that ran
/// (docs/02-architecture.md §5). It can be rebuilt from the sessions' event logs (D37), so it's
/// never the only copy of anything.
///
/// One file per machine, shared by the app and the CLI, which may both run: in WAL mode readers
/// never wait. GRDB begins every write transaction `IMMEDIATE`, so a write takes the lock before
/// it reads and waits up to `busyTimeout` for another process's write, instead of failing when a
/// read lock can't be upgraded. GRDB serialises writes within a process. Only Engine writes,
/// through the repositories.
public struct IndexStore: Sendable {
  /// How long a write waits for another process's write to finish.
  static let busyTimeout: TimeInterval = 5

  let writer: any DatabaseWriter

  /// Opens the store at `url`, creating it and its folder if needed, and migrates it.
  public init(at url: URL) throws {
    try self.init(location: url.path) {
      try FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
      var configuration = Configuration()
      configuration.busyMode = .timeout(Self.busyTimeout)
      return try DatabasePool(path: url.path, configuration: configuration)
    }
  }

  /// An empty store in memory, for tests.
  public static func inMemory() throws -> IndexStore {
    try IndexStore(location: "memory") { try DatabaseQueue() }
  }

  /// Opens the store with `open` and migrates it; any failure is `STORAGE_FAILED`.
  private init(location: String, open: () throws -> any DatabaseWriter) throws {
    do {
      writer = try open()
      try Self.migrator.migrate(writer)
    } catch let error as CrampetError {
      throw error
    } catch {
      throw CrampetError(
        code: .storageFailed, message: "Couldn't open the index at \(location): \(error)",
        hint: "It can be rebuilt from the sessions' event logs: move it aside and run again.")
    }
  }

  /// The migrations applied to the store, in the order they apply.
  public func appliedMigrations() async throws -> [String] {
    try await read("read the index's migrations") { db in
      let applied = try Self.migrator.appliedIdentifiers(db)
      return Self.migrator.migrations.filter(applied.contains)
    }
  }

  /// Runs `updates` in one transaction; errors from SQLite become `STORAGE_FAILED`.
  func write<T: Sendable>(_ action: String, _ updates: @Sendable (Database) throws -> T)
    async throws -> T
  {
    try await storing(action) { try await writer.write(updates) }
  }

  func read<T: Sendable>(_ action: String, _ value: @Sendable (Database) throws -> T)
    async throws -> T
  {
    try await storing(action) { try await writer.read(value) }
  }

  private func storing<T>(_ action: String, _ operation: () async throws -> T) async throws -> T {
    do {
      return try await operation()
    } catch let error as CrampetError {
      throw error
    } catch {
      try Task.checkCancellation()
      throw CrampetError(code: .storageFailed, message: "Couldn't \(action): \(error)")
    }
  }
}
