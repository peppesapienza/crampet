//! The index against the Swift build's (13 §2, §8): the schema the migrations create is
//! `contracts/baseline/run/shape.txt`'s, a `crampet.sqlite` the Swift build wrote
//! (`golden/swift-index`, written by a throwaway Swift test over the calls `write_the_golden_rows`
//! makes) opens, migrates and reads back here, and the same calls here write the same rows.

use crate::support;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crampet_device::{DeviceAlert, DeviceLocale, OsVersion};
use crampet_execution::{
    Divergence, HealMode, Revision, Run, RunRepository, RunResult, RunResultStatus, RunSetup,
    RunStatus, StepPath, StepResult, StepStatus, StepWarning, Trigger,
};
use crampet_flows::StepId;
use crampet_persistence::{IndexStore, SqliteProjectRepository, SqliteRunRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Platform, ProjectId, RunId, SessionId};
use crampet_projects::ProjectRepository;
use rusqlite::Connection;
use rusqlite::types::ValueRef;
use support::{TemporaryFolder, since_reference};

fn golden_index() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/swift-index/crampet.sqlite")
}

/// The schema's lines in `shape.txt`, as `sqlite3 .schema` prints them.
fn baseline_schema() -> String {
    let shape = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/baseline/run/shape.txt"),
    )
    .unwrap();
    let start = shape.find("# index schema\n").unwrap() + "# index schema\n".len();
    let end = shape[start..].find("migration\t").unwrap() + start;
    shape[start..end].replace("\r\n", "\n")
}

/// `sqlite3 .schema` of the file at `path`, without SQLite's own tables, and its migrations as
/// the shape lists them.
fn schema(path: &Path) -> (String, Vec<String>) {
    let connection = Connection::open(path).unwrap();
    let mut statement = connection
        .prepare(
            "SELECT sql FROM sqlite_master WHERE sql IS NOT NULL \
             AND name NOT LIKE 'sqlite_%' ORDER BY rowid",
        )
        .unwrap();
    let lines: Vec<String> = statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|sql| sql.unwrap() + ";\n")
        .collect();
    let mut statement = connection
        .prepare("SELECT identifier FROM grdb_migrations ORDER BY identifier")
        .unwrap();
    let migrations = statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    (lines.concat(), migrations)
}

/// Every row of every table, each value with its storage class, so a REAL that differs in its
/// last bit or a text that differs in one byte shows.
fn rows(path: &Path) -> Vec<String> {
    let connection = Connection::open(path).unwrap();
    let tables = [
        "grdb_migrations",
        "projects",
        "flow_snapshots",
        "runs",
        "run_results",
        "called_flows",
        "step_results",
    ];
    let mut out = Vec::new();
    for table in tables {
        let mut statement = connection
            .prepare(&format!("SELECT * FROM {table}"))
            .unwrap();
        let columns = statement.column_count();
        let mut found = statement.query([]).unwrap();
        while let Some(row) = found.next().unwrap() {
            let values: Vec<String> = (0..columns)
                .map(|index| match row.get_ref(index).unwrap() {
                    ValueRef::Null => "NULL".to_owned(),
                    ValueRef::Integer(value) => format!("i{value}"),
                    ValueRef::Real(value) => format!("r{:x}", value.to_bits()),
                    ValueRef::Text(text) => format!("t{}", String::from_utf8_lossy(text)),
                    ValueRef::Blob(blob) => format!("b{blob:?}"),
                })
                .collect();
            out.push(format!("{table}\t{}", values.join("\t")));
        }
    }
    out.sort();
    out
}

#[tokio::test]
async fn the_migrations_create_the_swift_builds_schema() {
    // Given no index
    let folder = TemporaryFolder::new();
    let path = folder.join("crampet.sqlite");

    // When one is created
    let store = IndexStore::open(&path).unwrap();
    drop(store);

    // Then its schema is the baseline's
    assert_eq!(
        schema(&path),
        (baseline_schema(), vec!["v1".to_owned(), "v2".to_owned()])
    );
}

/// A copy of the Swift build's index, so opening it (which writes WAL files) leaves the fixture
/// as it is.
fn swift_index(folder: &TemporaryFolder) -> PathBuf {
    let path = folder.join("crampet.sqlite");
    fs::copy(golden_index(), &path).unwrap();
    path
}

#[tokio::test]
async fn a_swift_written_index_opens_migrates_and_reads_back() {
    // Given the Swift build's index, with the first tables of the baseline schema
    let folder = TemporaryFolder::new();
    let path = swift_index(&folder);
    let (tables, migrations) = schema(&path);
    assert!(baseline_schema().starts_with(&tables), "{tables}");
    assert_eq!(migrations, ["v1"]);

    // When opened
    let store = IndexStore::open(&path).unwrap();
    assert_eq!(store.applied_migrations().await.unwrap(), ["v1", "v2"]);

    // Then its projects read back
    let projects = SqliteProjectRepository::new(store.clone())
        .projects()
        .await
        .unwrap();
    assert_eq!(
        projects
            .iter()
            .map(|p| (p.id.as_str(), p.root.clone(), p.seen_at))
            .collect::<Vec<_>>(),
        [
            (
                PROJECT,
                PathBuf::from("/work/app"),
                since_reference(813_661_920.5)
            ),
            (
                "other",
                PathBuf::from("/work/other app"),
                since_reference(813_661_900.0)
            ),
        ]
    );

    // And its runs
    let runs = SqliteRunRepository::new(store);
    let (run, other) = (golden_run(), other_run());
    let read = runs.run(&run.id).await.unwrap().unwrap();
    assert_eq!(
        read,
        Run {
            status: RunStatus::Completed,
            finished_at: Some(since_reference(813_661_981.75)),
            ..run.clone()
        }
    );
    assert_eq!(
        runs.run_in_session(&other.session_id).await.unwrap(),
        Some(other)
    );

    // And their results, steps and flow texts
    assert_swift_results(&runs, &run).await;
}

async fn assert_swift_results(runs: &SqliteRunRepository, run: &Run) {
    let results = runs.results(&run.id).await.unwrap();
    let pay = &results[0];
    assert_eq!(pay.flow_id.as_str(), "pay.card");
    assert_eq!(pay.duration, Duration::from_millis(4_250));
    assert_eq!(pay.finished_at, since_reference(813_661_926.000_000_1));
    assert_eq!(pay.stopped_at, Some(StepPath::from_raw("s2")));
    assert_eq!(pay.error, Some(pay_error()));
    assert_eq!(
        pay.called_versions,
        HashMap::from([(FlowId::new("auth.login"), results[1].version)])
    );
    assert_eq!(
        pay.steps
            .iter()
            .map(|step| (step.path.raw_value(), step.duration, step.warnings.clone()))
            .collect::<Vec<_>>(),
        [
            ("s1/s1".to_owned(), Duration::from_millis(120), Vec::new()),
            ("s1".to_owned(), Duration::from_millis(1_999), warnings()),
            ("s2".to_owned(), Duration::from_millis(120), Vec::new()),
        ]
    );
    assert_eq!(results[1].stopped_at, Some(StepPath::PRECONDITIONS));
    assert_eq!(
        runs.flow_text(pay.version).await.unwrap().as_deref(),
        Some(PAY)
    );
    assert_eq!(
        runs.history(
            &FlowId::new("auth.login"),
            &ProjectId::new(PROJECT),
            Some(RunResultStatus::Error),
            None,
            5
        )
        .await
        .unwrap(),
        results[1..]
    );
}

#[tokio::test]
async fn the_same_calls_write_the_swift_builds_rows() {
    // Given a new index
    let folder = TemporaryFolder::new();
    let path = folder.join("rust/crampet.sqlite");

    // When the Swift generator's calls are made
    write_the_golden_rows(IndexStore::open(&path).unwrap()).await;
    let golden = swift_index(&folder);
    // Migrated, so both list the same migrations.
    drop(IndexStore::open(&golden).unwrap());

    // Then every row is the same
    assert_eq!(rows(&path), rows(&golden));
}

const PROJECT: &str = "8E2F0B6C-3A51-4D0B-9C1E-5B7A1F2D4C33";
const LOGIN: &str = "crampet: 0\nid: auth.login\nname: Sign in\nintent: Sign in\nsteps: []\n";
const PAY: &str =
    "crampet: 0\nid: pay.card\nname: Pay\nintent: Pay by card / Apple Pay\nsteps: []\n";

fn golden_run() -> Run {
    Run {
        id: RunId::parse("6A0E3F7C-1B2D-4C5E-8F90-A1B2C3D4E5F6").unwrap(),
        ..Run::new(
            ProjectId::new(PROJECT),
            SessionId::parse("0B9E4C1A-7F2D-4E3B-8A6C-5D1F9E2B7A30").unwrap(),
            RunSetup {
                platform: Platform::Ios,
                device_name: "iPhone 17".to_owned(),
                os_name: "iOS".to_owned(),
                os_version: OsVersion::new(vec![27, 0]),
                locale: DeviceLocale::standard(),
                services_off: std::collections::BTreeSet::new(),
                build: Some("b1d".to_owned()),
                revision: Some(Revision {
                    commit: "abc123".to_owned(),
                    is_dirty: true,
                }),
                trigger: Trigger::Cli,
                environment: Some("staging".to_owned()),
                heal_mode: HealMode::Off,
            },
            since_reference(813_661_921.123_456_7),
        )
    }
}

fn other_run() -> Run {
    Run {
        id: RunId::parse("7B1F4A8D-2C3E-4D6F-9A01-B2C3D4E5F607").unwrap(),
        ..Run::new(
            ProjectId::new("other"),
            SessionId::parse("1C0F5D2B-8A3E-4F4C-9B7D-6E2A0F3C8B41").unwrap(),
            RunSetup {
                platform: Platform::Ios,
                device_name: "Crampet iPhone 17 (iOS 27.0)".to_owned(),
                os_name: "iOS".to_owned(),
                os_version: OsVersion::new(vec![27, 0, 1]),
                locale: DeviceLocale::standard(),
                services_off: std::collections::BTreeSet::new(),
                build: None,
                revision: None,
                trigger: Trigger::App,
                environment: None,
                heal_mode: HealMode::Propose,
            },
            since_reference(813_661_930.0),
        )
    }
}

fn pay_error() -> CrampetError {
    CrampetError::new(Code::SelectorNotFound, "No element matches \"Pay\"")
        .with_hint("Check the label/id")
}

fn warnings() -> Vec<StepWarning> {
    vec![
        StepWarning::SelectorDrift { fallback: 1 },
        StepWarning::NoEffect,
        StepWarning::Interruption {
            alert: DeviceAlert {
                title: Some("Allow “App” to use /dev/camera?".to_owned()),
                message: None,
                buttons: vec!["Allow".to_owned(), "Don't".to_owned()],
            },
            pressed: "Allow".to_owned(),
        },
    ]
}

fn step(
    path: &str,
    flow: &str,
    status: StepStatus,
    warnings: Vec<StepWarning>,
    error: Option<CrampetError>,
    milliseconds: u64,
) -> StepResult {
    StepResult {
        path: StepPath::new(path.split('/').map(StepId::from).collect()),
        flow_id: FlowId::new(flow),
        status,
        duration: Duration::from_millis(milliseconds),
        warnings,
        error,
        snapshot: None,
        screenshot: None,
    }
}

/// What the Swift generator did, call for call.
#[expect(
    clippy::too_many_lines,
    reason = "one call per line of the Swift generator"
)]
async fn write_the_golden_rows(store: IndexStore) {
    let projects = SqliteProjectRepository::new(store.clone());
    projects
        .record(
            &ProjectId::new(PROJECT),
            Path::new("/work/app"),
            since_reference(813_661_920.5),
        )
        .await
        .unwrap();
    projects
        .record(
            &ProjectId::new("other"),
            Path::new("/work/other app"),
            since_reference(813_661_900.0),
        )
        .await
        .unwrap();
    let runs = SqliteRunRepository::new(store);
    let run = golden_run();
    runs.insert(&run).await.unwrap();
    runs.insert(&other_run()).await.unwrap();

    let texts = |pairs: &[(&str, &str)]| -> HashMap<FlowId, String> {
        pairs
            .iter()
            .map(|(id, text)| (FlowId::new(*id), (*text).to_owned()))
            .collect()
    };
    let result = RunResult {
        flow_id: FlowId::new("pay.card"),
        status: RunResultStatus::Failed,
        duration: Duration::from_nanos(4_250_999_999),
        steps: vec![
            step(
                "s1/s1",
                "auth.login",
                StepStatus::Passed,
                Vec::new(),
                None,
                120,
            ),
            step(
                "s1",
                "pay.card",
                StepStatus::Passed,
                warnings(),
                None,
                1_999,
            ),
            step(
                "s2",
                "pay.card",
                StepStatus::Failed,
                Vec::new(),
                Some(pay_error()),
                120,
            ),
        ],
        divergence: Some(Divergence {
            path: StepPath::from_raw("s2"),
            flow_id: FlowId::new("pay.card"),
            intent: "Pay".to_owned(),
            error: pay_error(),
            snapshot: None,
            screenshot: None,
            app_state: None,
            crash: None,
        }),
    };
    runs.append(
        &result,
        &texts(&[("pay.card", PAY), ("auth.login", LOGIN)]),
        since_reference(813_661_926.000_000_1),
        &run.id,
    )
    .await
    .unwrap();
    runs.append(
        &RunResult {
            flow_id: FlowId::new("auth.login"),
            status: RunResultStatus::Error,
            duration: Duration::ZERO,
            steps: Vec::new(),
            divergence: Some(Divergence {
                path: StepPath::PRECONDITIONS,
                flow_id: FlowId::new("auth.login"),
                intent: "Sign in".to_owned(),
                error: CrampetError::new(Code::AppNotRunning, "Launch failed"),
                snapshot: None,
                screenshot: None,
                app_state: None,
                crash: None,
            }),
        },
        &texts(&[("auth.login", LOGIN)]),
        since_reference(813_661_927.0),
        &run.id,
    )
    .await
    .unwrap();
    runs.finish(
        &run.id,
        RunStatus::Completed,
        since_reference(813_661_981.75),
    )
    .await
    .unwrap();
}
