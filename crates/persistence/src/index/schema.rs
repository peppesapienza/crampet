//! The index's schema (docs/02-architecture.md §5.1), one migration per version. Never edit a
//! migration that has shipped: add one.
//!
//! v1's statements are the ones GRDB's schema DSL ran in the Swift build, word for word: SQLite
//! keeps a table's text as it was created, and the two builds share the file, so `.schema` must
//! read the same (contracts/baseline/run/shape.txt).
//!
//! Conventions, as in Postgres: plural `snake_case` tables, `snake_case` columns, foreign keys
//! `<table in the singular>_id`. Domain ids are text; dates are seconds since Foundation's
//! reference date (a `REAL`); durations are whole milliseconds; enums are stored by raw value;
//! step paths are step ids joined by `/` (empty for preconditions).

/// GRDB's table of applied migrations, which the Swift build created.
pub(super) const MIGRATIONS_TABLE: &str =
    "CREATE TABLE IF NOT EXISTS grdb_migrations (identifier TEXT NOT NULL PRIMARY KEY)";

/// Each migration, by identifier, in order.
pub(super) const MIGRATIONS: &[(&str, &str)] = &[("v1", V1), ("v2", V2)];

const V1: &str = r#"
CREATE TABLE "projects" ("id" TEXT PRIMARY KEY NOT NULL, "root" TEXT NOT NULL, "seen_at" DOUBLE NOT NULL);
CREATE TABLE "flow_snapshots" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "text_key" INTEGER NOT NULL, "text" TEXT NOT NULL);
CREATE INDEX "flow_snapshots_on_text_key" ON "flow_snapshots"("text_key");
CREATE TRIGGER flow_snapshot_once BEFORE INSERT ON flow_snapshots
WHEN EXISTS (
  SELECT 1 FROM flow_snapshots WHERE text_key = NEW.text_key AND text = NEW.text)
BEGIN
  SELECT RAISE(ABORT, 'This flow text is already stored as a snapshot.');
END;
CREATE TABLE "runs" ("id" TEXT PRIMARY KEY NOT NULL, "project_id" TEXT NOT NULL REFERENCES "projects"("id") ON DELETE CASCADE, "session_id" TEXT NOT NULL UNIQUE, "status" TEXT NOT NULL, "started_at" DOUBLE NOT NULL, "finished_at" DOUBLE, "platform" TEXT NOT NULL, "device_name" TEXT NOT NULL, "os_name" TEXT NOT NULL, "os_version" TEXT NOT NULL, "locale" TEXT NOT NULL, "build" TEXT, "git_commit" TEXT, "git_dirty" BOOLEAN, "started_by" TEXT NOT NULL, "environment" TEXT, "heal_mode" TEXT NOT NULL, CHECK ((git_commit IS NULL) = (git_dirty IS NULL)));
CREATE INDEX "run_by_project" ON "runs"("project_id", "started_at");
CREATE TABLE "run_results" ("id" INTEGER PRIMARY KEY AUTOINCREMENT, "run_id" TEXT NOT NULL REFERENCES "runs"("id") ON DELETE CASCADE, "position" INTEGER NOT NULL, "flow_id" TEXT NOT NULL, "flow_snapshot_id" INTEGER NOT NULL REFERENCES "flow_snapshots"("id"), "status" TEXT NOT NULL, "duration_ms" INTEGER NOT NULL, "finished_at" DOUBLE NOT NULL, "stopped_at" TEXT, "error_code" TEXT, "error_message" TEXT, "error_hint" TEXT, UNIQUE ("run_id", "position"));
CREATE INDEX "run_results_on_flow_snapshot_id" ON "run_results"("flow_snapshot_id");
CREATE INDEX "run_result_by_flow" ON "run_results"("flow_id", "finished_at");
CREATE TABLE "called_flows" ("run_result_id" INTEGER NOT NULL REFERENCES "run_results"("id") ON DELETE CASCADE, "flow_id" TEXT NOT NULL, "flow_snapshot_id" INTEGER NOT NULL REFERENCES "flow_snapshots"("id"), PRIMARY KEY ("run_result_id", "flow_id"));
CREATE INDEX "called_flows_on_flow_snapshot_id" ON "called_flows"("flow_snapshot_id");
CREATE TABLE "step_results" ("run_result_id" INTEGER NOT NULL REFERENCES "run_results"("id") ON DELETE CASCADE, "position" INTEGER NOT NULL, "path" TEXT NOT NULL, "flow_id" TEXT NOT NULL, "status" TEXT NOT NULL, "duration_ms" INTEGER NOT NULL, "warnings" TEXT NOT NULL, "error_code" TEXT, "error_message" TEXT, "error_hint" TEXT, PRIMARY KEY ("run_result_id", "position"));
"#;

const V2: &str = r#"
CREATE TABLE "heals" ("id" TEXT PRIMARY KEY NOT NULL, "project_id" TEXT NOT NULL REFERENCES "projects"("id") ON DELETE CASCADE, "run_id" TEXT NOT NULL REFERENCES "runs"("id") ON DELETE CASCADE, "flow_id" TEXT NOT NULL, "started_at" DOUBLE NOT NULL, "state" TEXT NOT NULL, "class" TEXT, "cost_usd" DOUBLE NOT NULL, "decision" TEXT);
CREATE INDEX "heal_by_project" ON "heals"("project_id", "started_at");
"#;
