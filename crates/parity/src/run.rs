//! The run path (`--e2e`): `parity_capture_run` and `parity_analyse_run`. `scripts/soak-fixture.sh`
//! runs the soak, then the sessions it wrote are read from the machine store. macOS only: it
//! needs a simulator and `~/Library/Application Support/Crampet`.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::Layout;
use crate::normalise::Normaliser;
use crate::tolerance::stats;

/// The machine store and the fixture's sessions in it.
#[derive(Debug, Clone)]
pub struct Store {
    pub folder: PathBuf,
    pub project_id: String,
}

impl Store {
    /// The store the CLI under test writes to: `CRAMPET_STORE` when set, else the macOS default the
    /// Swift build and the Rust one share.
    pub fn machine(layout: &Layout) -> Result<Self, String> {
        let folder = if let Some(store) = std::env::var_os("CRAMPET_STORE") {
            PathBuf::from(store)
        } else {
            let home = std::env::var_os("HOME").ok_or("HOME isn't set")?;
            Path::new(&home).join("Library/Application Support/Crampet")
        };
        Ok(Self {
            folder,
            project_id: layout.project_id()?,
        })
    }

    fn session_folder(&self, session: &str) -> PathBuf {
        self.folder
            .join("projects")
            .join(&self.project_id)
            .join("sessions")
            .join(session)
    }

    /// The fixture's sessions, sorted.
    pub fn sessions(&self) -> Vec<String> {
        let folder = self.session_folder("");
        let mut sessions: Vec<String> = fs::read_dir(folder).map_or_default(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        });
        sessions.sort();
        sessions
    }

    fn index(&self) -> Result<Connection, String> {
        Connection::open_with_flags(
            self.folder.join("crampet.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|error| format!("can't open the index: {error}"))
    }

    /// What run session `session` wrote, normalised (`parity_run_shape`): its folder's files,
    /// its events' types in order, the index's schema and the rows the run added. What differs
    /// per run (ids, times, durations, snapshot ids, sizes) is left out.
    pub fn shape(&self, session: &str) -> Result<String, String> {
        let folder = self.session_folder(session);
        let mut text = String::from("# session folder (files, relative)\n");
        let mut files = Vec::new();
        walk(&folder, ".", &mut files);
        files.sort();
        for file in files {
            text.push_str(&file);
            text.push('\n');
        }
        text.push_str("\n# events.ndjson: seq and event type\n");
        let events = fs::read_to_string(folder.join("events.ndjson")).unwrap_or_default();
        for line in events.lines().filter(|line| !line.trim().is_empty()) {
            // jq stops at the first line it can't read.
            let Some(row) = event_row(line) else { break };
            text.push_str(&row);
            text.push('\n');
        }
        text.push_str("\n# index schema\n");
        let index = self.index()?;
        let schema = rows(
            &index,
            "SELECT sql || ';' FROM sqlite_schema WHERE type != 'meta' AND sql IS NOT NULL \
             ORDER BY rowid",
            &[],
        )?;
        for line in schema.lines() {
            if !line.starts_with("CREATE TABLE sqlite_") {
                text.push_str(line);
                text.push('\n');
            }
        }
        let migrations = rows(
            &index,
            "SELECT identifier FROM grdb_migrations ORDER BY identifier",
            &[],
        )?;
        for line in migrations.lines() {
            let _ = writeln!(text, "migration\t{line}");
        }
        text.push_str("\n# index rows for the run\n");
        let run = rows(
            &index,
            "SELECT id FROM runs WHERE session_id = ?1",
            &[session],
        )?;
        let run = run.trim_end_matches('\n');
        for query in [
            "SELECT 'runs', status, platform, started_by, environment, heal_mode,
                finished_at IS NOT NULL, git_commit IS NOT NULL FROM runs WHERE id = ?1",
            "SELECT 'run_results', position, flow_id, status, stopped_at, error_code
              FROM run_results WHERE run_id = ?1 ORDER BY position",
            "SELECT 'called_flows', r.flow_id, c.flow_id FROM called_flows c
              JOIN run_results r ON r.id = c.run_result_id WHERE r.run_id = ?1
              ORDER BY r.position, c.flow_id",
            "SELECT 'step_results', r.flow_id, s.position, s.path, s.flow_id, s.status,
                s.warnings, s.error_code
              FROM step_results s JOIN run_results r ON r.id = s.run_result_id
              WHERE r.run_id = ?1 ORDER BY r.position, s.position",
        ] {
            text.push_str(&rows(&index, query, &[run])?);
        }
        text.push_str("\n# index row counts for the run\n");
        text.push_str(&rows(
            &index,
            "SELECT 'runs', count(*) FROM runs WHERE id = ?1
              UNION ALL SELECT 'run_results', count(*) FROM run_results WHERE run_id = ?1
              UNION ALL SELECT 'called_flows', count(*) FROM called_flows c
                JOIN run_results r ON r.id = c.run_result_id WHERE r.run_id = ?1
              UNION ALL SELECT 'step_results', count(*) FROM step_results s
                JOIN run_results r ON r.id = s.run_result_id WHERE r.run_id = ?1",
            &[run],
        )?);
        Ok(text)
    }

    /// Per-flow results of run session `session`: `flow_id<TAB>status<TAB>duration_ms` lines.
    pub fn flows(&self, session: &str) -> Result<String, String> {
        rows(
            &self.index()?,
            "SELECT r.flow_id, r.status, r.duration_ms FROM run_results r
              JOIN runs ON runs.id = r.run_id WHERE runs.session_id = ?1 ORDER BY r.position",
            &[session],
        )
    }

    /// Whether `session`'s events say it ran on the simulator called `device`.
    fn ran_on(&self, session: &str, device: &str) -> bool {
        let Ok(events) = fs::read_to_string(self.session_folder(session).join("events.ndjson"))
        else {
            return false;
        };
        let mut matched = false;
        for line in events.lines().filter(|line| !line.trim().is_empty()) {
            let Ok(event) = serde_json::from_str::<Value>(line) else {
                return false; // jq fails the whole file.
            };
            matched |= event
                .pointer("/event/runStarted/setup/deviceName")
                .and_then(Value::as_str)
                == Some(device);
        }
        matched
    }

    /// `jq -r .at` of the session's first event.
    fn started_at(&self, session: &str) -> String {
        let events = fs::read_to_string(self.session_folder(session).join("events.ndjson"))
            .unwrap_or_default();
        let first = events.lines().next().unwrap_or_default();
        serde_json::from_str::<Value>(first)
            .ok()
            .map_or_else(String::new, |event| jq_text(&event["at"]))
    }
}

/// Every file and folder under `folder`, as `find . -mindepth 1` prints them.
fn walk(folder: &Path, prefix: &str, found: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
        found.push(path.clone());
        if is_dir {
            walk(&entry.path(), &path, found);
        }
    }
}

/// `"\(.seq)\t\(.event | keys[0])"` of one event line.
fn event_row(line: &str) -> Option<String> {
    let event: Value = serde_json::from_str(line).ok()?;
    let mut keys: Vec<&String> = event.get("event")?.as_object()?.keys().collect();
    keys.sort();
    Some(format!("{}\t{}", jq_text(&event["seq"]), keys.first()?))
}

/// A value as jq's string interpolation and `-r` print it.
fn jq_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The rows of `query`, as `sqlite3 -separator $'\t'` prints them: one line per row, NULL as
/// nothing.
fn rows(index: &Connection, query: &str, values: &[&str]) -> Result<String, String> {
    let failed = |error: rusqlite::Error| format!("the index query failed: {error}");
    let mut statement = index.prepare(query).map_err(failed)?;
    let columns = statement.column_count();
    let parameters = rusqlite::params_from_iter(values.iter());
    let mut result = statement.query(parameters).map_err(failed)?;
    let mut text = String::new();
    while let Some(row) = result.next().map_err(failed)? {
        let cells: Vec<String> = (0..columns)
            .map(|column| match row.get_ref(column) {
                Ok(ValueRef::Null) | Err(_) => String::new(),
                Ok(ValueRef::Integer(value)) => value.to_string(),
                Ok(ValueRef::Real(value)) => format!("{value:?}"),
                Ok(ValueRef::Text(bytes) | ValueRef::Blob(bytes)) => {
                    String::from_utf8_lossy(bytes).into_owned()
                }
            })
            .collect();
        text.push_str(&cells.join("\t"));
        text.push('\n');
    }
    Ok(text)
}

/// The simulator's name, as a run records it (`deviceName`), from its udid.
pub fn device_name(udid: &str) -> Option<String> {
    let output = Command::new("xcrun")
        .args(["simctl", "list", "-j", "devices"])
        .output()
        .ok()?;
    let list: Value = serde_json::from_slice(&output.stdout).ok()?;
    list["devices"]
        .as_object()?
        .values()
        .filter_map(Value::as_array)
        .flatten()
        .find(|device| device["udid"].as_str() == Some(udid))
        .and_then(|device| device["name"].as_str().map(str::to_owned))
}

/// `soak-fixture.sh --cli` with `runs` runs on simulator `device`, then the sessions they wrote.
/// Work files go in `work`, the baseline-shaped results in `out`; the soak's output in `log`.
pub fn capture(
    layout: &Layout,
    cli: &Path,
    runs: u64,
    device: &str,
    work: &Path,
    out: &Path,
    log: &Path,
) -> Result<(), String> {
    let io = |error: std::io::Error| error.to_string();
    fs::create_dir_all(work).map_err(io)?;
    fs::create_dir_all(out).map_err(io)?;
    let store = Store::machine(layout)?;
    let name = device_name(device).ok_or_else(|| format!("no simulator {device}"))?;
    fs::write(work.join("device"), &name).map_err(io)?;
    let before: BTreeSet<String> = store.sessions().into_iter().collect();
    let log_file = fs::File::create(log).map_err(io)?;
    // The soak exits non-zero when a run fails, which the tolerance allows: only what it wrote
    // decides.
    Command::new(layout.root.join("scripts/soak-fixture.sh"))
        .arg("--cli")
        .arg(cli)
        .args(["--runs", &runs.to_string(), "--device-id", device, "--out"])
        .arg(work.join("soak"))
        .stdin(Stdio::null())
        .stdout(log_file.try_clone().map_err(io)?)
        .stderr(log_file)
        .status()
        .map_err(|error| format!("can't run the soak: {error}"))?;
    // This simulator's run sessions, oldest first: another session may be running the fixture
    // elsewhere on the machine at the same time.
    let mut sessions: Vec<(String, String)> = store
        .sessions()
        .into_iter()
        .filter(|session| !before.contains(session) && store.ran_on(session, &name))
        .map(|session| (store.started_at(&session), session))
        .collect();
    sessions.sort();
    let sessions: Vec<String> = sessions.into_iter().map(|(_, session)| session).collect();
    let mut listed = String::new();
    for session in &sessions {
        listed.push_str(session);
        listed.push('\n');
    }
    fs::write(work.join("sessions"), listed).map_err(io)?;
    if sessions.len() as u64 != runs {
        return Err(format!(
            "found {} run sessions on {name}, not {runs}",
            sessions.len()
        ));
    }
    analyse(layout, &store, runs, &sessions, &name, work, out)
}

/// The second half of [`capture`]: reads `sessions` and the soak's outputs in `work/soak` into
/// the results in `out`.
pub fn analyse(
    layout: &Layout,
    store: &Store,
    runs: u64,
    sessions: &[String],
    device: &str,
    work: &Path,
    out: &Path,
) -> Result<(), String> {
    let io = |error: std::io::Error| error.to_string();
    let soak = fs::read_to_string(work.join("soak/runs.tsv")).map_err(io)?;
    fs::write(out.join("soak.tsv"), &soak).map_err(io)?;
    let soak: Vec<Vec<&str>> = soak
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    let passed_row = |row: &&Vec<&str>| row.get(1).is_some_and(|code| number(code) == Some(0.0));
    // Shapes, the report and times come from the runs that passed: a run the simulator broke (a
    // `simctl launch` timeout, XCTest losing the app) stops early and writes less.
    let mut first: Option<String> = None;
    let mut last = 0;
    let mut same = 0;
    let mut flows = String::new();
    for (run, session) in (1_u32..).zip(sessions) {
        let code = soak
            .iter()
            .find(|row| row.first().and_then(|cell| number(cell)) == Some(f64::from(run)))
            .and_then(|row| row.get(1).copied());
        let shape = store.shape(session)?;
        fs::write(work.join(format!("shape-{run}.txt")), &shape).map_err(io)?;
        if code != Some("0") {
            continue;
        }
        last = run;
        let first = first.get_or_insert_with(|| shape.clone());
        if *first == shape {
            same += 1;
        }
        flows.push_str(&store.flows(session)?);
    }
    let Some(first) = first else {
        return Err(format!(
            "no run passed; see {}",
            work.join("soak").display()
        ));
    };
    fs::write(out.join("shape.txt"), first).map_err(io)?;
    let log = fs::read_to_string(work.join(format!("soak/run-{last}.log"))).map_err(io)?;
    let report = Normaliser::new(&layout.root)
        .with_tmp(work)
        .with_device(device)
        .apply(&log);
    fs::write(out.join("report.txt"), report).map_err(io)?;

    let walls: Vec<String> = soak
        .iter()
        .filter(passed_row)
        .filter_map(|row| row.get(2).map(|cell| (*cell).to_owned()))
        .collect();
    let passed = soak.iter().filter(passed_row).count();
    let (min, median, max) = stats(&walls).unwrap_or_default();
    fs::write(
        out.join("summary.tsv"),
        format!(
            "runs\t{runs}\npassed\t{passed}\nsame_shape\t{same}\n\
             wall_s_min\t{min}\nwall_s_median\t{median}\nwall_s_max\t{max}\n"
        ),
    )
    .map_err(io)?;

    let rows: Vec<Vec<&str>> = flows
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    let ids: BTreeSet<&str> = rows.iter().filter_map(|row| row.first().copied()).collect();
    let mut table = String::from("flow\truns\tmin_ms\tmedian_ms\tmax_ms\n");
    for id in ids {
        let durations: Vec<String> = rows
            .iter()
            .filter(|row| row.first() == Some(&id))
            .map(|row| row.get(2).copied().unwrap_or_default().to_owned())
            .collect();
        let (min, median, max) = stats(&durations).unwrap_or_default();
        let _ = writeln!(table, "{id}	{}	{min}	{median}	{max}", durations.len());
    }
    fs::write(out.join("flows.tsv"), table).map_err(io)
}

/// A cell as awk reads a number.
fn number(cell: &str) -> Option<f64> {
    cell.trim().parse().ok()
}
