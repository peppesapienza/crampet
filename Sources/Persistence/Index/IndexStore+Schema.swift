import GRDB

extension IndexStore {
  /// The index's schema, one migration per version. Never edit a migration that has shipped: add
  /// one. The schema is documented in docs/02-architecture.md §5.1.
  ///
  /// Conventions: ids from the domain (`ProjectID`, `RunID`, `SessionID`) as text; dates as
  /// seconds since Foundation's reference date (2001-01-01 UTC), a `REAL` that round-trips a
  /// `Date` exactly; durations in whole milliseconds; enums by raw value; step paths as step ids
  /// joined by `/` (empty for preconditions).
  static let migrator: DatabaseMigrator = {
    var migrator = DatabaseMigrator()
    migrator.registerMigration("v1") { db in
      try db.execute(
        sql: """
          CREATE TABLE project (
            id      TEXT PRIMARY KEY NOT NULL,
            root    TEXT NOT NULL,
            seen_at REAL NOT NULL
          );

          -- D23: each distinct canonical flow text once; its id is the version (FlowSnapshotID).
          -- text_key (FNV-1a of the text) only finds candidates; texts are compared whole, and
          -- IMMEDIATE write transactions keep two writers from storing one text twice.
          CREATE TABLE flow_snapshot (
            id       INTEGER PRIMARY KEY,
            text_key INTEGER NOT NULL,
            text     TEXT NOT NULL
          );
          CREATE INDEX flow_snapshot_by_key ON flow_snapshot(text_key);

          CREATE TABLE run (
            id          TEXT PRIMARY KEY NOT NULL,
            project_id  TEXT NOT NULL REFERENCES project(id) ON DELETE CASCADE,
            session_id  TEXT NOT NULL UNIQUE,
            status      TEXT NOT NULL,
            started_at  REAL NOT NULL,
            finished_at REAL,
            platform    TEXT NOT NULL,
            device_name TEXT NOT NULL,
            os_name     TEXT NOT NULL,
            os_version  TEXT NOT NULL,
            locale      TEXT NOT NULL,
            build       TEXT,
            git_commit  TEXT,
            git_dirty   BOOLEAN,
            started_by  TEXT NOT NULL,
            environment TEXT,
            heal_mode   TEXT NOT NULL
          );
          CREATE INDEX run_by_project ON run(project_id, started_at);

          -- One flow's run; position orders them within the run.
          CREATE TABLE run_result (
            id               INTEGER PRIMARY KEY,
            run_id           TEXT NOT NULL REFERENCES run(id) ON DELETE CASCADE,
            position         INTEGER NOT NULL,
            flow_id          TEXT NOT NULL,
            flow_snapshot_id INTEGER NOT NULL REFERENCES flow_snapshot(id),
            status           TEXT NOT NULL,
            duration_ms      INTEGER NOT NULL,
            finished_at      REAL NOT NULL,
            stopped_at       TEXT,
            error_code       TEXT,
            error_message    TEXT,
            error_hint       TEXT,
            UNIQUE (run_id, position)
          );
          CREATE INDEX run_result_by_flow ON run_result(flow_id, finished_at);

          -- The versions of the flows a result called with runFlow.
          CREATE TABLE run_result_called_flow (
            result_id        INTEGER NOT NULL REFERENCES run_result(id) ON DELETE CASCADE,
            flow_id          TEXT NOT NULL,
            flow_snapshot_id INTEGER NOT NULL REFERENCES flow_snapshot(id),
            PRIMARY KEY (result_id, flow_id)
          ) WITHOUT ROWID;

          CREATE TABLE step_result (
            result_id     INTEGER NOT NULL REFERENCES run_result(id) ON DELETE CASCADE,
            position      INTEGER NOT NULL,
            path          TEXT NOT NULL,
            flow_id       TEXT NOT NULL,
            status        TEXT NOT NULL,
            duration_ms   INTEGER NOT NULL,
            warnings      TEXT NOT NULL, -- JSON array of StepResult.Warning
            error_code    TEXT,
            error_message TEXT,
            error_hint    TEXT,
            PRIMARY KEY (result_id, position)
          ) WITHOUT ROWID;
          """)
    }
    return migrator
  }()
}
