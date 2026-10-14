import CrampetPrimitives
import CrampetProjects
import Foundation
import GRDB

/// The projects this machine knows, in the index (`crampet.sqlite`).
public struct SQLiteProjectRepository: ProjectRepository {
  let store: IndexStore

  public init(store: IndexStore) {
    self.store = store
  }

  public func record(_ project: ProjectID, root: URL, at date: Date) async throws {
    try await store.write("record project \(project)") { db in
      try db.execute(
        sql: """
          INSERT INTO project (id, root, seen_at) VALUES (?, ?, ?)
          ON CONFLICT (id) DO UPDATE SET root = excluded.root, seen_at = excluded.seen_at
          """,
        arguments: [project.rawValue, root.path, date])
    }
  }

  public func projects() async throws -> [KnownProject] {
    try await store.read("read the known projects") { db in
      try Row.fetchAll(db, sql: "SELECT * FROM project ORDER BY seen_at DESC").map { row in
        KnownProject(
          id: ProjectID(rawValue: try row.decode(forColumn: "id")),
          root: URL(
            filePath: try row.decode(String.self, forColumn: "root"), directoryHint: .isDirectory),
          seenAt: try row.decode(forColumn: "seen_at"))
      }
    }
  }
}
