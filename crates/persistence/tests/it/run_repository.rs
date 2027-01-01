//! `SqliteRunRepository` on an in-memory index: runs, results with
//! their steps, and flow versions stored once (D23).

use crate::support;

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
async fn a_run_is_recorded_and_finished() {
    // Given a recorded run
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;

    // When / Then it reads back as inserted
    assert_eq!(fixture.runs.run(&run.id).await.unwrap(), Some(run.clone()));

    // When it finishes
    fixture
        .runs
        .finish(&run.id, RunStatus::Completed, start() + secs(60))
        .await
        .unwrap();

    // Then it reads back finished, and an unknown id reads as none
    let finished = fixture.runs.run(&run.id).await.unwrap().unwrap();
    assert_eq!(finished.status, RunStatus::Completed);
    assert_eq!(finished.finished_at, Some(start() + secs(60)));
    assert_eq!(finished.setup, run.setup);
    assert_eq!(fixture.runs.run(&RunId::new()).await.unwrap(), None);
}

#[tokio::test]
async fn a_run_is_found_by_its_session() {
    // Given two runs
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    fixture.run_at(start() + secs(600)).await;

    // When / Then a session finds its own, and an unknown one none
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
async fn the_same_canonical_text_is_the_same_version() {
    // Given two runs
    let fixture = Fixture::new().await;
    let first = fixture.run_at(start()).await;
    let second = fixture.run_at(start() + secs(600)).await;
    let runs = &fixture.runs;

    // When results are appended with the same text, then an edited one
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

    // Then only the edit is a new version (D23)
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
    // Given another text stored under the flow's key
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

    // When a result is appended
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

    // Then it gets its own version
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
    // Given a flow text already stored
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

    // When it's inserted again
    let again = insert(fixture.store.clone()).await;

    // Then SQLite refuses it
    expect_code(Code::StorageFailed, again);
}

#[tokio::test]
async fn the_schema_keeps_a_git_revision_whole() {
    // Given a run with a git revision
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let id = run.id.to_string();

    // When half of the revision is cleared
    let updated = fixture
        .store
        .write("update", move |transaction| {
            transaction.execute("UPDATE runs SET git_dirty = NULL WHERE id = ?", [id])?;
            Ok(())
        })
        .await;

    // Then SQLite refuses it
    expect_code(Code::StorageFailed, updated);
}

/// `pay.card` signing in first, then drifting, warned and failing at `s2`.
fn failed_payment(error: &CrampetError) -> RunResult {
    RunResult {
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
    }
}

#[tokio::test]
async fn steps_errors_and_called_flows_versions_are_kept() {
    // Given a failed result that called another flow
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let error = CrampetError::new(Code::SelectorNotFound, "No element matches")
        .with_hint("Check the label");
    let result = failed_payment(&error);

    // When it's appended, and then the called flow's own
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

    // Then both read back
    let results = fixture.runs.results(&run.id).await.unwrap();
    assert_eq!(results, [recorded, login.clone()]);

    // And the first keeps the called version, error and steps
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
async fn what_append_returns_is_what_reads_back() {
    // Given times finer than the index keeps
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

    // When a result is appended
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

    // Then it's rounded as stored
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
async fn a_runs_status_and_finish_time_must_agree() {
    // Given a setup
    let fixture = Fixture::new().await;
    let setup = fixture.run_at(start()).await.setup;

    // When a contradictory run is inserted
    for (status, finished_at) in [
        (RunStatus::Running, Some(start())),
        (RunStatus::Completed, None),
    ] {
        let run = Run {
            status,
            finished_at,
            ..Run::new(project(), SessionId::new(), setup.clone(), start())
        };

        // Then it's refused
        expect_code(Code::InvalidArguments, fixture.runs.insert(&run).await);
    }
}

#[tokio::test]
async fn history_is_newest_first_and_per_project() {
    // Given results of a flow in two runs here and one elsewhere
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

    // When / Then history lists this project's, newest first
    let ids = |results: Vec<crampet_execution::RecordedResult>| {
        results.into_iter().map(|r| r.run_id).collect::<Vec<_>>()
    };
    let login = flow("auth.login");
    let history = runs
        .history(&login, &project(), None, None, 10)
        .await
        .unwrap();
    assert_eq!(ids(history), [new.id, old.id]);

    // And filters by status
    let last_green = runs
        .history(&login, &project(), Some(RunResultStatus::Passed), None, 1)
        .await
        .unwrap();
    assert_eq!(ids(last_green), [old.id]);

    // And by time
    let before = runs
        .history(&login, &project(), None, Some(start() + secs(300)), 10)
        .await
        .unwrap();
    assert_eq!(ids(before), [old.id]);

    // And runs are listed the same way, up to a limit
    let listed = |runs: Vec<Run>| runs.into_iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(
        listed(runs.runs(&project(), 10).await.unwrap()),
        [new.id, old.id]
    );
    assert_eq!(listed(runs.runs(&project(), 1).await.unwrap()), [new.id]);
}

#[tokio::test]
async fn the_latest_result_of_each_flow_is_the_projects_newest() {
    // Given two flows, run again here and elsewhere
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

    // When the latest are asked for
    let latest = runs.latest_results(&project()).await.unwrap();

    // Then each flow has its newest result here
    let mut keys: Vec<&str> = latest.keys().map(FlowId::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["auth.login", "pay.card"]);
    assert_eq!(latest[&flow("auth.login")].run_id, new.id);
    assert_eq!(latest[&flow("auth.login")].status, RunResultStatus::Failed);
    assert_eq!(latest[&flow("pay.card")].run_id, old.id);
    assert_eq!(latest[&flow("auth.login")].steps.len(), 1);

    // And an unknown project has none
    assert!(
        runs.latest_results(&ProjectId::new("empty"))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_finished_run_cant_change() {
    // Given a running run
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let runs = &fixture.runs;

    // When / Then it can't be finished as running
    expect_code(
        Code::InvalidArguments,
        // And once cancelled
        runs.finish(&run.id, RunStatus::Running, start() + secs(1))
            .await,
    );
    runs.finish(&run.id, RunStatus::Cancelled, start() + secs(1))
        .await
        .unwrap();

    // It takes no result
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

    // And no second finish, as an unknown run takes none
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
    // Given a result that ran `auth.login` too
    let fixture = Fixture::new().await;
    let run = fixture.run_at(start()).await;
    let result = RunResult {
        flow_id: flow("pay.card"),
        status: RunResultStatus::Passed,
        duration: Duration::ZERO,
        steps: vec![passed_step(&["s1", "s1"], "auth.login")],
        divergence: None,
    };

    // When appended without that text
    expect_code(
        Code::InvalidArguments,
        fixture
            .runs
            .append(&result, &texts(&[("pay.card", PAY)]), start(), &run.id)
            .await,
    );

    // Then nothing is recorded
    assert_eq!(fixture.runs.results(&run.id).await.unwrap(), []);
}

#[tokio::test]
async fn a_run_needs_a_known_project() {
    // Given one known project
    let fixture = Fixture::new().await;

    // When / Then a run of another is refused
    expect_code(
        Code::StorageFailed,
        fixture.start_run(ProjectId::new("unknown"), start()).await,
    );
}

/// A retried flow has a result for each attempt (D85).
#[tokio::test]
async fn a_retried_flow_is_listed_once_and_a_flaky_one_counts_as_passed() {
    // Given a run with two attempts of each flow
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

    // When its statuses and the passed history are asked for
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

    // Then each flow is listed once: a retry that couldn't go on doesn't replace the failure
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
