//! `SqliteRunRepository` on an in-memory index: runs, results with
//! their steps, and flow versions stored once (D23).

mod support;

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crampet_device::{DeviceAlert, DeviceLocale, OsVersion};
use crampet_execution::{
    Divergence, HealMode, RecordedStep, Revision, Run, RunRepository, RunResult, RunResultStatus,
    RunSetup, RunStatus, StepPath, StepResult, StepStatus, StepWarning, Trigger,
};
use crampet_flows::StepId;
use crampet_persistence::index::lookup_key;
use crampet_persistence::{IndexStore, SqliteProjectRepository, SqliteRunRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{
    CrampetError, FlowId, FlowSnapshotId, Platform, ProjectId, RunId, SessionId,
};
use crampet_projects::ProjectRepository;
use support::{expect_code, since_1970, since_reference};

const LOGIN: &str = "id: auth.login\nintent: Sign in\nsteps: []\n";
const PAY: &str = "id: pay.card\nintent: Pay by card\nsteps: []\n";

fn project() -> ProjectId {
    ProjectId::new("8E2F0B6C-3A51-4D0B-9C1E-5B7A1F2D4C33")
}

fn start() -> SystemTime {
    since_1970(1_791_900_000.0)
}

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn flow(id: &str) -> FlowId {
    FlowId::new(id)
}

fn texts(pairs: &[(&str, &str)]) -> HashMap<FlowId, String> {
    pairs
        .iter()
        .map(|(id, text)| (flow(id), (*text).to_owned()))
        .collect()
}

struct Fixture {
    store: IndexStore,
    runs: SqliteRunRepository,
}

impl Fixture {
    async fn new() -> Self {
        let store = IndexStore::in_memory().unwrap();
        SqliteProjectRepository::new(store.clone())
            .record(&project(), Path::new("/work/app"), start())
            .await
            .unwrap();
        Self {
            runs: SqliteRunRepository::new(store.clone()),
            store,
        }
    }

    async fn record_project(&self, id: &str) {
        SqliteProjectRepository::new(self.store.clone())
            .record(&ProjectId::new(id), Path::new("/work/other"), start())
            .await
            .unwrap();
    }

    async fn start_run(&self, project: ProjectId, at: SystemTime) -> Result<Run, CrampetError> {
        let run = Run::new(
            project,
            SessionId::new(),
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
            at,
        );
        self.runs.insert(&run).await?;
        Ok(run)
    }

    async fn run_at(&self, at: SystemTime) -> Run {
        self.start_run(project(), at).await.unwrap()
    }
}

fn step(
    path: &[&str],
    flow_id: &str,
    status: StepStatus,
    warnings: Vec<StepWarning>,
    error: Option<CrampetError>,
) -> StepResult {
    StepResult {
        path: StepPath::new(path.iter().map(|id| StepId::from(*id)).collect()),
        flow_id: flow(flow_id),
        status,
        duration: Duration::from_millis(120),
        warnings,
        error,
        snapshot: None,
        screenshot: None,
    }
}

fn passed_step(path: &[&str], flow_id: &str) -> StepResult {
    step(path, flow_id, StepStatus::Passed, Vec::new(), None)
}

fn passed(flow_id: &str) -> RunResult {
    RunResult {
        flow_id: flow(flow_id),
        status: RunResultStatus::Passed,
        duration: secs(1),
        steps: vec![passed_step(&["s1"], flow_id)],
        divergence: None,
    }
}

fn divergence(path: StepPath, flow_id: &str, intent: &str, error: CrampetError) -> Divergence {
    Divergence {
        path,
        flow_id: flow(flow_id),
        intent: intent.to_owned(),
        error,
        snapshot: None,
        screenshot: None,
        app_state: None,
        crash: None,
    }
}

fn failed(flow_id: &str) -> RunResult {
    let error = CrampetError::new(Code::Timeout, "Timed out");
    RunResult {
        flow_id: flow(flow_id),
        status: RunResultStatus::Failed,
        duration: secs(1),
        steps: vec![step(
            &["s1"],
            flow_id,
            StepStatus::Failed,
            Vec::new(),
            Some(error.clone()),
        )],
        divergence: Some(divergence(StepPath::from_raw("s1"), flow_id, "Tap", error)),
    }
}

fn recorded_step(step: &StepResult) -> RecordedStep {
    RecordedStep {
        path: step.path.clone(),
        flow_id: step.flow_id.clone(),
        status: step.status,
        duration: step.duration,
        warnings: step.warnings.clone(),
        error: step.error.clone(),
    }
}

#[tokio::test]
async fn records_a_run_and_reads_it_back() {
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    assert_eq!(fixture.runs.run(&run.id).await.unwrap(), Some(run.clone()));

    fixture
        .runs
        .finish(&run.id, RunStatus::Completed, start() + secs(60))
        .await
        .unwrap();

    let finished = fixture.runs.run(&run.id).await.unwrap().unwrap();
    assert_eq!(finished.status, RunStatus::Completed);
    assert_eq!(finished.finished_at, Some(start() + secs(60)));
    assert_eq!(finished.setup, run.setup);
    assert_eq!(fixture.runs.run(&RunId::new()).await.unwrap(), None);
}

#[tokio::test]
async fn finds_the_run_of_a_session() {
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    fixture.run_at(start() + secs(600)).await;

    assert_eq!(
        fixture.runs.run_in_session(&run.session_id).await.unwrap(),
        Some(run)
    );
    assert_eq!(
        fixture
            .runs
            .run_in_session(&SessionId::new())
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn same_canonical_text_is_the_same_version() {
    let fixture = Fixture::new().await;
    let first = fixture.run_at(start()).await;
    let second = fixture.run_at(start() + secs(600)).await;
    let runs = &fixture.runs;

    let a = runs
        .append(
            &passed("auth.login"),
            &texts(&[("auth.login", LOGIN)]),
            start() + secs(10),
            &first.id,
        )
        .await
        .unwrap();
    let b = runs
        .append(
            &passed("auth.login"),
            &texts(&[("auth.login", LOGIN)]),
            start() + secs(610),
            &second.id,
        )
        .await
        .unwrap();
    let edited_text = format!("{LOGIN}tags: [smoke]\n");
    let edited = runs
        .append(
            &passed("auth.login"),
            &texts(&[("auth.login", &edited_text)]),
            start() + secs(620),
            &second.id,
        )
        .await
        .unwrap();

    assert_eq!(a.version, b.version);
    assert_ne!(edited.version, a.version);
    assert_eq!(
        runs.flow_text(a.version).await.unwrap().as_deref(),
        Some(LOGIN)
    );
    assert_eq!(runs.flow_text(FlowSnapshotId(999)).await.unwrap(), None);
}

#[tokio::test]
async fn a_shared_lookup_key_still_compares_texts() {
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let other = fixture
        .store
        .write("insert", |transaction| {
            transaction.execute(
                "INSERT INTO flow_snapshots (text_key, text) VALUES (?, ?)",
                (lookup_key(LOGIN), "another flow with the same key"),
            )?;
            Ok(FlowSnapshotId(transaction.last_insert_rowid()))
        })
        .await
        .unwrap();

    let recorded = fixture
        .runs
        .append(
            &passed("auth.login"),
            &texts(&[("auth.login", LOGIN)]),
            start(),
            &run.id,
        )
        .await
        .unwrap();

    assert_ne!(recorded.version, other);
    assert_eq!(
        fixture
            .runs
            .flow_text(recorded.version)
            .await
            .unwrap()
            .as_deref(),
        Some(LOGIN)
    );
}

#[tokio::test]
async fn the_schema_stores_a_text_once() {
    let fixture = Fixture::new().await;
    let insert = |store: IndexStore| async move {
        store
            .write("insert", |transaction| {
                transaction.execute(
                    "INSERT INTO flow_snapshots (text_key, text) VALUES (?, ?)",
                    (lookup_key(LOGIN), LOGIN),
                )?;
                Ok(())
            })
            .await
    };
    insert(fixture.store.clone()).await.unwrap();

    expect_code(Code::StorageFailed, insert(fixture.store.clone()).await);
}

#[tokio::test]
async fn the_schema_keeps_a_git_revision_whole() {
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let id = run.id.to_string();
    let updated = fixture
        .store
        .write("update", move |transaction| {
            transaction.execute("UPDATE runs SET git_dirty = NULL WHERE id = ?", [id])?;
            Ok(())
        })
        .await;
    expect_code(Code::StorageFailed, updated);
}

#[tokio::test]
async fn keeps_steps_errors_and_the_versions_of_called_flows() {
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let error = CrampetError::new(Code::SelectorNotFound, "No element matches")
        .with_hint("Check the label");
    let result = RunResult {
        flow_id: flow("pay.card"),
        status: RunResultStatus::Failed,
        duration: Duration::from_millis(4_250),
        steps: vec![
            passed_step(&["s1", "s1"], "auth.login"),
            step(
                &["s1"],
                "pay.card",
                StepStatus::Passed,
                vec![
                    StepWarning::SelectorDrift { fallback: 1 },
                    StepWarning::NoEffect,
                    StepWarning::Interruption {
                        alert: DeviceAlert {
                            title: Some("Allow?".to_owned()),
                            message: None,
                            buttons: vec!["Allow".to_owned()],
                        },
                        pressed: "Allow".to_owned(),
                    },
                ],
                None,
            ),
            step(
                &["s2"],
                "pay.card",
                StepStatus::Failed,
                Vec::new(),
                Some(error.clone()),
            ),
        ],
        divergence: Some(divergence(
            StepPath::from_raw("s2"),
            "pay.card",
            "Pay",
            error.clone(),
        )),
    };

    let recorded = fixture
        .runs
        .append(
            &result,
            &texts(&[("pay.card", PAY), ("auth.login", LOGIN), ("unused", "x")]),
            start() + secs(5),
            &run.id,
        )
        .await
        .unwrap();
    let login = fixture
        .runs
        .append(
            &passed("auth.login"),
            &texts(&[("auth.login", LOGIN)]),
            start() + secs(9),
            &run.id,
        )
        .await
        .unwrap();

    let results = fixture.runs.results(&run.id).await.unwrap();
    assert_eq!(results, [recorded, login.clone()]);
    let stored = &results[0];
    assert_eq!(
        stored.called_versions,
        HashMap::from([(flow("auth.login"), login.version)])
    );
    assert_eq!(
        fixture
            .runs
            .flow_text(stored.version)
            .await
            .unwrap()
            .as_deref(),
        Some(PAY)
    );
    assert_eq!(stored.status, RunResultStatus::Failed);
    assert_eq!(stored.duration, Duration::from_millis(4_250));
    assert_eq!(stored.stopped_at, Some(StepPath::from_raw("s2")));
    assert_eq!(stored.error, Some(error));
    assert_eq!(
        stored.steps,
        result.steps.iter().map(recorded_step).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn reads_back_exactly_what_it_returns() {
    let fixture = Fixture::new().await;
    let start = since_reference(812_345_678.123_456_7);
    let run = fixture.run_at(start).await;
    assert_eq!(fixture.runs.run(&run.id).await.unwrap(), Some(run.clone()));

    let result = RunResult {
        flow_id: flow("auth.login"),
        status: RunResultStatus::Passed,
        duration: Duration::from_nanos(1_234_567_891),
        steps: vec![StepResult {
            duration: Duration::from_micros(5_678),
            ..passed_step(&["s1"], "auth.login")
        }],
        divergence: None,
    };
    let recorded = fixture
        .runs
        .append(
            &result,
            &texts(&[("auth.login", LOGIN)]),
            since_reference(812_345_678.123_456_7 + 1.000_000_1),
            &run.id,
        )
        .await
        .unwrap();

    assert_eq!(recorded.duration, Duration::from_millis(1_234));
    assert_eq!(
        recorded
            .steps
            .iter()
            .map(|s| s.duration)
            .collect::<Vec<_>>(),
        [Duration::from_millis(5)]
    );
    assert_eq!(fixture.runs.results(&run.id).await.unwrap(), [recorded]);
}

#[tokio::test]
async fn a_runs_status_and_finish_time_agree() {
    let fixture = Fixture::new().await;
    let setup = fixture.run_at(start()).await.setup;
    for (status, finished_at) in [
        (RunStatus::Running, Some(start())),
        (RunStatus::Completed, None),
    ] {
        let run = Run {
            status,
            finished_at,
            ..Run::new(project(), SessionId::new(), setup.clone(), start())
        };
        expect_code(Code::InvalidArguments, fixture.runs.insert(&run).await);
    }
}

#[tokio::test]
async fn preconditions_keep_an_empty_path() {
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let error = CrampetError::new(Code::AppNotRunning, "Launch failed");
    let result = RunResult {
        flow_id: flow("auth.login"),
        status: RunResultStatus::Error,
        duration: Duration::ZERO,
        steps: Vec::new(),
        divergence: Some(divergence(
            StepPath::PRECONDITIONS,
            "auth.login",
            "Sign in",
            error,
        )),
    };

    fixture
        .runs
        .append(&result, &texts(&[("auth.login", LOGIN)]), start(), &run.id)
        .await
        .unwrap();

    let results = fixture.runs.results(&run.id).await.unwrap();
    assert_eq!(results[0].stopped_at, Some(StepPath::PRECONDITIONS));
}

#[tokio::test]
async fn history_is_newest_first_and_per_project() {
    let fixture = Fixture::new().await;
    fixture.record_project("other").await;
    let old = fixture.run_at(start()).await;
    let new = fixture.run_at(start() + secs(600)).await;
    let elsewhere = fixture
        .start_run(ProjectId::new("other"), start() + secs(900))
        .await
        .unwrap();
    let flows = texts(&[("auth.login", LOGIN)]);
    let runs = &fixture.runs;
    runs.append(&passed("auth.login"), &flows, start(), &old.id)
        .await
        .unwrap();
    runs.append(&failed("auth.login"), &flows, start() + secs(600), &new.id)
        .await
        .unwrap();
    runs.append(
        &passed("auth.login"),
        &flows,
        start() + secs(900),
        &elsewhere.id,
    )
    .await
    .unwrap();

    let ids = |results: Vec<crampet_execution::RecordedResult>| {
        results.into_iter().map(|r| r.run_id).collect::<Vec<_>>()
    };
    let login = flow("auth.login");
    let history = runs
        .history(&login, &project(), None, None, 10)
        .await
        .unwrap();
    assert_eq!(ids(history), [new.id, old.id]);
    let last_green = runs
        .history(&login, &project(), Some(RunResultStatus::Passed), None, 1)
        .await
        .unwrap();
    assert_eq!(ids(last_green), [old.id]);
    let before = runs
        .history(&login, &project(), None, Some(start() + secs(300)), 10)
        .await
        .unwrap();
    assert_eq!(ids(before), [old.id]);
    let listed = |runs: Vec<Run>| runs.into_iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(
        listed(runs.runs(&project(), 10).await.unwrap()),
        [new.id, old.id]
    );
    assert_eq!(listed(runs.runs(&project(), 1).await.unwrap()), [new.id]);
}

#[tokio::test]
async fn latest_results_are_the_newest_of_each_flow_in_the_project() {
    let fixture = Fixture::new().await;
    fixture.record_project("other").await;
    let old = fixture.run_at(start()).await;
    let new = fixture.run_at(start() + secs(600)).await;
    let elsewhere = fixture
        .start_run(ProjectId::new("other"), start() + secs(900))
        .await
        .unwrap();
    let flows = texts(&[("auth.login", LOGIN), ("pay.card", PAY)]);
    let runs = &fixture.runs;
    runs.append(&passed("auth.login"), &flows, start(), &old.id)
        .await
        .unwrap();
    runs.append(&passed("pay.card"), &flows, start(), &old.id)
        .await
        .unwrap();
    runs.append(&failed("auth.login"), &flows, start() + secs(600), &new.id)
        .await
        .unwrap();
    runs.append(
        &passed("pay.card"),
        &flows,
        start() + secs(900),
        &elsewhere.id,
    )
    .await
    .unwrap();

    let latest = runs.latest_results(&project()).await.unwrap();

    let mut keys: Vec<&str> = latest.keys().map(FlowId::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["auth.login", "pay.card"]);
    assert_eq!(latest[&flow("auth.login")].run_id, new.id);
    assert_eq!(latest[&flow("auth.login")].status, RunResultStatus::Failed);
    assert_eq!(latest[&flow("pay.card")].run_id, old.id);
    assert_eq!(latest[&flow("auth.login")].steps.len(), 1);
    assert!(
        runs.latest_results(&ProjectId::new("empty"))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_finished_run_cant_change() {
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let runs = &fixture.runs;
    expect_code(
        Code::InvalidArguments,
        runs.finish(&run.id, RunStatus::Running, start() + secs(1))
            .await,
    );
    runs.finish(&run.id, RunStatus::Cancelled, start() + secs(1))
        .await
        .unwrap();

    expect_code(
        Code::InvalidArguments,
        runs.append(
            &passed("auth.login"),
            &texts(&[("auth.login", LOGIN)]),
            start() + secs(2),
            &run.id,
        )
        .await,
    );
    expect_code(
        Code::InvalidArguments,
        runs.finish(&run.id, RunStatus::Completed, start() + secs(3))
            .await,
    );
    expect_code(
        Code::InvalidArguments,
        runs.finish(&RunId::new(), RunStatus::Completed, start() + secs(3))
            .await,
    );
}

#[tokio::test]
async fn every_flow_that_ran_needs_its_text() {
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let result = RunResult {
        flow_id: flow("pay.card"),
        status: RunResultStatus::Passed,
        duration: Duration::ZERO,
        steps: vec![passed_step(&["s1", "s1"], "auth.login")],
        divergence: None,
    };

    expect_code(
        Code::InvalidArguments,
        fixture
            .runs
            .append(&result, &texts(&[("pay.card", PAY)]), start(), &run.id)
            .await,
    );
    assert_eq!(fixture.runs.results(&run.id).await.unwrap(), []);
}

#[tokio::test]
async fn a_run_needs_a_known_project() {
    let fixture = Fixture::new().await;
    expect_code(
        Code::StorageFailed,
        fixture.start_run(ProjectId::new("unknown"), start()).await,
    );
}

/// A retried flow has a result for each attempt (D85).
#[tokio::test]
async fn a_retried_flow_is_listed_once_and_a_flaky_one_counts_as_passed() {
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let flows = texts(&[("auth.login", LOGIN), ("pay.card", PAY)]);
    let flaky = RunResult {
        status: RunResultStatus::Flaky,
        ..passed("auth.login")
    };
    let errored = RunResult {
        status: RunResultStatus::Error,
        ..failed("pay.card")
    };
    for (seconds, result) in [failed("auth.login"), flaky, failed("pay.card"), errored]
        .iter()
        .enumerate()
    {
        let finished = start() + secs(seconds as u64);
        fixture
            .runs
            .append(result, &flows, finished, &run.id)
            .await
            .unwrap();
    }

    let statuses = fixture.runs.statuses(&[run.id]).await.unwrap();
    let green = fixture
        .runs
        .history(
            &flow("auth.login"),
            &project(),
            Some(RunResultStatus::Passed),
            None,
            5,
        )
        .await
        .unwrap();

    // A retry that couldn't go on doesn't replace the failure before it.
    assert_eq!(
        statuses[&run.id],
        [
            (flow("auth.login"), RunResultStatus::Flaky),
            (flow("pay.card"), RunResultStatus::Failed),
        ]
    );
    assert_eq!(green.len(), 1);
    assert_eq!(green[0].status, RunResultStatus::Flaky);
}
