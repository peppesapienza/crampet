import GRDB

extension IndexStore {
  /// The index's schema, one migration per version. Never edit a migration that has shipped: add
  /// one. The schema is documented in docs/02-architecture.md §5.1; the records that read and
  /// write each table are in IndexRecords.swift.
  ///
  /// Conventions: tables and columns are camelCase, as the records name them; ids from the domain
  /// (`ProjectID`, `RunID`, `SessionID`) are text; dates are seconds since Foundation's reference
  /// date (2001-01-01 UTC), a `REAL` that round-trips a `Date` exactly; durations are whole
  /// milliseconds; enums are stored by raw value; step paths are step ids joined by `/` (empty for
  /// preconditions).
  static let migrator: DatabaseMigrator = {
    var migrator = DatabaseMigrator()
    migrator.registerMigration("v1") { db in
      try db.create(table: "project") { t in
        t.primaryKey("id", .text)
        t.column("root", .text).notNull()
        t.column("seenAt", .double).notNull()
      }

      // D23: each distinct canonical flow text once; its id is the version (FlowSnapshotID).
      // textKey (FNV-1a of the text) only finds candidates: texts are compared whole. The
      // trigger keeps a text from being stored twice without a second copy of every text in a
      // UNIQUE index (the schema DSL has no triggers).
      try db.create(table: "flowSnapshot") { t in
        t.autoIncrementedPrimaryKey("id")
        t.column("textKey", .integer).notNull().indexed()
        t.column("text", .text).notNull()
      }
      try db.execute(
        sql: """
          CREATE TRIGGER flowSnapshotOnce BEFORE INSERT ON flowSnapshot
          WHEN EXISTS (
            SELECT 1 FROM flowSnapshot WHERE textKey = NEW.textKey AND text = NEW.text)
          BEGIN
            SELECT RAISE(ABORT, 'This flow text is already stored as a snapshot.');
          END
          """)

      try db.create(table: "run") { t in
        t.primaryKey("id", .text)
        // Indexed by runByProject.
        t.belongsTo("project", onDelete: .cascade, indexed: false).notNull()
        t.column("sessionId", .text).notNull().unique()
        t.column("status", .text).notNull()
        t.column("startedAt", .double).notNull()
        t.column("finishedAt", .double)
        t.column("platform", .text).notNull()
        t.column("deviceName", .text).notNull()
        t.column("osName", .text).notNull()
        t.column("osVersion", .text).notNull()
        t.column("locale", .text).notNull()
        t.column("build", .text)
        t.column("gitCommit", .text)
        t.column("gitDirty", .boolean)
        t.column("startedBy", .text).notNull()
        t.column("environment", .text)
        t.column("healMode", .text).notNull()
        t.check(sql: "(gitCommit IS NULL) = (gitDirty IS NULL)")
      }
      try db.create(index: "runByProject", on: "run", columns: ["projectId", "startedAt"])

      // One flow's run; position orders them within the run.
      try db.create(table: "runResult") { t in
        t.autoIncrementedPrimaryKey("id")
        // Indexed by the unique key on (runId, position).
        t.belongsTo("run", onDelete: .cascade, indexed: false).notNull()
        t.column("position", .integer).notNull()
        t.column("flowId", .text).notNull()
        t.belongsTo("flowSnapshot").notNull()
        t.column("status", .text).notNull()
        t.column("durationMs", .integer).notNull()
        t.column("finishedAt", .double).notNull()
        t.column("stoppedAt", .text)
        t.column("errorCode", .text)
        t.column("errorMessage", .text)
        t.column("errorHint", .text)
        t.uniqueKey(["runId", "position"])
      }
      try db.create(index: "runResultByFlow", on: "runResult", columns: ["flowId", "finishedAt"])

      // The versions of the flows a result called with runFlow.
      try db.create(table: "calledFlow") { t in
        t.primaryKey {
          t.belongsTo("runResult", onDelete: .cascade)
          t.column("flowId", .text)
        }
        t.belongsTo("flowSnapshot").notNull()
      }

      try db.create(table: "stepResult") { t in
        t.primaryKey {
          t.belongsTo("runResult", onDelete: .cascade)
          t.column("position", .integer)
        }
        t.column("path", .text).notNull()
        t.column("flowId", .text).notNull()
        t.column("status", .text).notNull()
        t.column("durationMs", .integer).notNull()
        t.column("warnings", .text).notNull()  // JSON array of StepResult.Warning
        t.column("errorCode", .text)
        t.column("errorMessage", .text)
        t.column("errorHint", .text)
      }
    }
    return migrator
  }()
}
