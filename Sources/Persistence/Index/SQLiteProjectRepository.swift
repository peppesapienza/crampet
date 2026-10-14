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
      var record = ProjectRecord(id: project, root: root.path, seenAt: date)
      try record.save(db)
    }
  }

  public func projects() async throws -> [KnownProject] {
    try await store.read("read the known projects") { db in
      try ProjectRecord.order(ProjectRecord.Columns.seenAt.desc).fetchAll(db).map { record in
        KnownProject(
          id: record.id, root: URL(filePath: record.root, directoryHint: .isDirectory),
          seenAt: record.seenAt)
      }
    }
  }
}
