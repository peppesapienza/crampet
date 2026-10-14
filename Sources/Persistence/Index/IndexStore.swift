import CrampetPrimitives
import Foundation
import GRDB

/// `crampet.sqlite`: the index of projects, runs, their results and the flow versions that ran
/// (docs/02-architecture.md §5). It can be rebuilt from the sessions' event logs (D37), so it's
/// never the only copy of anything.
///
/// One file per machine, shared by the app and the CLI, which may both run: in WAL mode readers
/// never wait, and a writer waits up to `busyTimeout` for another process's write. GRDB
/// serialises writes within a process. Only Engine writes, through the repositories.
public struct IndexStore: Sendable {
  /// How long a write waits for another process's write to finish.
  static let busyTimeout: TimeInterval = 5

  let writer: any DatabaseWriter

  /// Opens the store at `url`, creating it and its folder if needed, and migrates it.
  public init(at url: URL) throws {
    do {
      try FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
      var configuration = Configuration()
      configuration.busyMode = .timeout(Self.busyTimeout)
      try self.init(writer: DatabasePool(path: url.path, configuration: configuration))
    } catch let error as CrampetError {
      throw error
    } catch {
      throw CrampetError(
        code: .storageFailed, message: "Couldn't open the index at \(url.path): \(error)",
        hint: "It can be rebuilt from the sessions' event logs: move it aside and run again.")
    }
  }

  /// An empty store in memory, for tests.
  public static func inMemory() throws -> IndexStore {
    try IndexStore(writer: DatabaseQueue())
  }

  private init(writer: some DatabaseWriter) throws {
    self.writer = writer
    try Self.migrator.migrate(writer)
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
