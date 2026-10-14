import GRDB

extension IndexStore {
  /// The index's schema, one migration per version. Never edit a migration that has shipped: add
  /// one. The schema is documented in docs/02-architecture.md §5.1; the records that read and
  /// write each table are in IndexRecords.swift.
  ///
  /// Conventions, as in Postgres: tables are plural and snake_case, columns snake_case (records
  /// convert their camelCase properties); foreign keys are `<table in the singular>_id`. Ids from
  /// the domain (`ProjectID`, `RunID`, `SessionID`) are text; dates are seconds since
  /// Foundation's reference date (2001-01-01 UTC), a `REAL` that round-trips a `Date` exactly;
  /// durations are whole milliseconds; enums are stored by raw value; step paths are step ids
  /// joined by `/` (empty for preconditions).
  static let migrator: DatabaseMigrator = {
    var migrator = DatabaseMigrator()
    migrator.registerMigration("v1") { db in
      try db.create(table: "projects") { t in
        t.primaryKey("id", .text)
        t.column("root", .text).notNull()
        t.column("seen_at", .double).notNull()
      }

      // D23: each distinct canonical flow text once; its id is the version (FlowSnapshotID).
      // text_key (FNV-1a of the text) only finds candidates: texts are compared whole. The
      // trigger keeps a text from being stored twice without a second copy of every text in a
      // UNIQUE index (the schema DSL has no triggers).
      try db.create(table: "flow_snapshots") { t in
        t.autoIncrementedPrimaryKey("id")
        t.column("text_key", .integer).notNull().indexed()
        t.column("text", .text).notNull()
      }
      try db.execute(
        sql: """
          CREATE TRIGGER flow_snapshot_once BEFORE INSERT ON flow_snapshots
          WHEN EXISTS (
            SELECT 1 FROM flow_snapshots WHERE text_key = NEW.text_key AND text = NEW.text)
          BEGIN
            SELECT RAISE(ABORT, 'This flow text is already stored as a snapshot.');
          END
          """)

      try db.create(table: "runs") { t in
        t.primaryKey("id", .text)
        // Indexed by run_by_project.
        t.column("project_id", .text).notNull().references("projects", onDelete: .cascade)
        t.column("session_id", .text).notNull().unique()
        t.column("status", .text).notNull()
        t.column("started_at", .double).notNull()
        t.column("finished_at", .double)
        t.column("platform", .text).notNull()
        t.column("device_name", .text).notNull()
        t.column("os_name", .text).notNull()
        t.column("os_version", .text).notNull()
        t.column("locale", .text).notNull()
        t.column("build", .text)
        t.column("git_commit", .text)
        t.column("git_dirty", .boolean)
        t.column("started_by", .text).notNull()
        t.column("environment", .text)
        t.column("heal_mode", .text).notNull()
        t.check(sql: "(git_commit IS NULL) = (git_dirty IS NULL)")
      }
      try db.create(index: "run_by_project", on: "runs", columns: ["project_id", "started_at"])

      // One flow's run; position orders them within the run.
      try db.create(table: "run_results") { t in
        t.autoIncrementedPrimaryKey("id")
        // Indexed by the unique key on (run_id, position).
        t.column("run_id", .text).notNull().references("runs", onDelete: .cascade)
        t.column("position", .integer).notNull()
        t.column("flow_id", .text).notNull()
        t.column("flow_snapshot_id", .integer).notNull().indexed().references("flow_snapshots")
        t.column("status", .text).notNull()
        t.column("duration_ms", .integer).notNull()
        t.column("finished_at", .double).notNull()
        t.column("stopped_at", .text)
        t.column("error_code", .text)
        t.column("error_message", .text)
        t.column("error_hint", .text)
        t.uniqueKey(["run_id", "position"])
      }
      try db.create(
        index: "run_result_by_flow", on: "run_results", columns: ["flow_id", "finished_at"])

      // The versions of the flows a result called with runFlow.
      try db.create(table: "called_flows") { t in
        t.primaryKey {
          t.column("run_result_id", .integer).notNull()
            .references("run_results", onDelete: .cascade)
          t.column("flow_id", .text).notNull()
        }
        t.column("flow_snapshot_id", .integer).notNull().indexed().references("flow_snapshots")
      }

      try db.create(table: "step_results") { t in
        t.primaryKey {
          t.column("run_result_id", .integer).notNull()
            .references("run_results", onDelete: .cascade)
          t.column("position", .integer).notNull()
        }
        t.column("path", .text).notNull()
        t.column("flow_id", .text).notNull()
        t.column("status", .text).notNull()
        t.column("duration_ms", .integer).notNull()
        t.column("warnings", .text).notNull()  // JSON array of StepResult.Warning
        t.column("error_code", .text)
        t.column("error_message", .text)
        t.column("error_hint", .text)
      }
    }
    return migrator
  }()
}
