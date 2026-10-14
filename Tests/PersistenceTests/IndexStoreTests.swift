import CrampetPersistence
import CrampetPrimitives
import Foundation
import Testing

/// The index file: versioned migrations, applied once, and the projects it knows.
struct IndexStoreTests {
  @Test func migratesANewStore() async throws {
    let store = try IndexStore.inMemory()
    #expect(try await store.appliedMigrations() == ["v1"])
  }

  @Test func reopensAFileWithoutMigratingAgain() async throws {
    let folder = FileManager.default.temporaryDirectory
      .appending(path: "crampet-index-\(UUID().uuidString)")
    defer { try? FileManager.default.removeItem(at: folder) }
    let url = folder.appending(path: "crampet.sqlite")

    let first = try IndexStore(at: url)
    try await SQLiteProjectRepository(store: first).record(
      "p1", root: URL(filePath: "/work/app"), at: Date(timeIntervalSince1970: 0))
    let second = try IndexStore(at: url)

    #expect(try await second.appliedMigrations() == ["v1"])
    #expect(try await SQLiteProjectRepository(store: second).projects().map(\.id) == ["p1"])
  }

  @Test func recordsWhereAProjectWasLastSeen() async throws {
    let projects = SQLiteProjectRepository(store: try IndexStore.inMemory())
    let start = Date(timeIntervalSince1970: 1_791_900_000)

    try await projects.record("a", root: URL(filePath: "/work/a"), at: start)
    try await projects.record("b", root: URL(filePath: "/work/b"), at: start + 1)
    try await projects.record("a", root: URL(filePath: "/moved/a"), at: start + 2)

    let known = try await projects.projects()
    #expect(known.map(\.id) == ["a", "b"])
    #expect(known[0].root.path == "/moved/a")
    #expect(known[0].seenAt == start + 2)
  }
}
