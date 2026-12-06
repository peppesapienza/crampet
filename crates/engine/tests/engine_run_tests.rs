//! `EngineRunTests.swift`: run sessions on a fake platform: the state machine, what's logged,
//! indexed and kept as evidence, replaying and following the log, and cancelling.
//! `theEngineKeepsOnlyTheLastEndedSessionsFolders` is in the engine's `started` module.

mod support;

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{ActionOutcome, ElementAction, ElementTarget, Snapshot, UIDriver};
use crampet_device_test_support::{Element, ScreenOnlyDriver, ScriptedDriver, ui_driver};
use crampet_engine::started::StartedSession;
use crampet_engine::{Engine, RunRequest, SessionEntry, SessionEvent, SessionState};
use crampet_execution::{HealMode, RunRepository, RunResultStatus, RunStatus};
use crampet_persistence::{EventLog, SqliteRunRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Role};
use crampet_projects::Project;
use support::{FakePlatform, collect, sim_1, summary};

const NO_ASSERTION: &str = "warning a/home.flow.yaml: Nothing is asserted after `s2`, the last \
                            action: the flow passes whatever it did";

/// Home, with a button to the next screen, then the next screen.
fn screens() -> Vec<Vec<Element>> {
    vec![
        vec![
            Element::new(Role::StaticText, "StaticText")
                .identifier("home.title")
                .label("Home"),
            Element::new(Role::Button, "Button")
                .identifier("home.next")
                .label("Next"),
        ],
        vec![
            Element::new(Role::StaticText, "StaticText")
                .identifier("next.title")
                .label("Next screen"),
        ],
    ]
}

/// A flow of one step that waits 200 ms at most.
fn flow(id: &str, step: &str, env: Option<&str>) -> String {
    let env = env.map_or_else(String::new, |env| format!("env: [{env}]\n"));
    format!(
        "crampet: 0
id: {id}
name: {id}
intent: Check {id}
{env}steps:
  - id: s1
    intent: Check it
    {step}
    timeoutMs: 200
"
    )
}

fn flows() -> BTreeMap<String, String> {
    BTreeMap::from([
        (
            "a/home.flow.yaml".to_owned(),
            r#"crampet: 0
id: a.home
name: Home
intent: Go from Home to the next screen
steps:
  - id: s1
    intent: Home shows its title
    assertVisible:
      selector: { id: "home.title" }
  - id: s2
    intent: Go to the next screen
    tapOn:
      selector: { id: "home.next" }
"#
            .to_owned(),
        ),
        (
            "b/next.flow.yaml".to_owned(),
            flow(
                "b.next",
                r#"assertVisible: { selector: { id: "next.title" } }"#,
                None,
            ),
        ),
        (
            "c/missing.flow.yaml".to_owned(),
            flow(
                "c.missing",
                r#"assertVisible: { selector: { id: "nowhere" } }"#,
                None,
            ),
        ),
        (
            "d/staging.flow.yaml".to_owned(),
            flow(
                "d.staging",
                r#"assertVisible: { selector: { text: "4321" } }"#,
                Some("staging"),
            ),
        ),
    ])
}

#[derive(Default)]
struct Setup {
    ui: Option<Arc<dyn UIDriver>>,
    build_failure: Option<CrampetError>,
    gated: bool,
    staging: Option<&'static str>,
    extra_flows: BTreeMap<String, String>,
    typed: Option<&'static str>,
}

async fn set_up(setup: Setup) -> (Engine, FakePlatform, Project) {
    let ui = setup
        .ui
        .unwrap_or_else(|| ui_driver(&Arc::new(ScriptedDriver::new(screens()))));
    let platform = FakePlatform::new(ui, setup.build_failure, setup.gated, setup.typed);
    let engine = support::engine_with(platform.adapters());
    let mut flows = flows();
    flows.extend(setup.extra_flows);
    let root = support::project(setup.staging, &flows);
    let project = engine.open_project(&root).await.unwrap();
    (engine, platform, project)
}

fn on_sim_1() -> RunRequest {
    RunRequest {
        device: Some(sim_1()),
        ..RunRequest::default()
    }
}

fn ids(raw: &[&str]) -> Vec<FlowId> {
    raw.iter().map(|id| FlowId::new(*id)).collect()
}

fn summaries(entries: &[SessionEntry]) -> Vec<String> {
    entries.iter().map(|entry| summary(&entry.event)).collect()
}

// A run

#[tokio::test]
#[allow(clippy::too_many_lines)] // One run, checked as the Swift test checks it.
async fn a_run_goes_through_its_states_and_records_everything() {
    let (engine, platform, project) = set_up(Setup::default()).await;

    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    let entries = collect(engine.events(&handle.session, 1).await).await;

    assert_eq!(handle.flows, ids(&["a.home", "b.next", "c.missing"]));
    assert_eq!(
        handle
            .skipped
            .iter()
            .map(|s| s.flow.clone())
            .collect::<Vec<_>>(),
        ids(&["d.staging"])
    );
    assert_eq!(
        summaries(&entries),
        [
            "state queued",
            "selected [a.home, b.next, c.missing] skipped [d.staging (staging)]",
            // The flow-set checks' warnings (O9).
            NO_ASSERTION,
            "state building",
            "state preparingDevice",
            "artifact driver.log",
            "runStarted iPhone 17 iOS 27.0 en_US 0123456789abcdef [a.home, b.next, c.missing]",
            "state executing",
            "flow a.home",
            "step a.home s1",
            "result a.home s1 passed",
            "step a.home s2",
            "result a.home s2 passed",
            "artifact a.home/001-s1.snapshot.json",
            "artifact a.home/002-s2.snapshot.json",
            "finished a.home passed",
            "flow b.next",
            "step b.next s1",
            "result b.next s1 passed",
            "artifact b.next/001-s1.snapshot.json",
            "finished b.next passed",
            "flow c.missing",
            "step c.missing s1",
            "result c.missing s1 failed",
            "artifact c.missing/001-s1.snapshot.json",
            "artifact c.missing/divergence.snapshot.json",
            "artifact c.missing/divergence.png",
            "finished c.missing failed",
            "state completed",
        ]
    );
    assert_eq!(
        entries.iter().map(|e| e.seq).collect::<Vec<_>>(),
        (1..=entries.len() as u64).collect::<Vec<_>>()
    );
    assert_eq!(
        platform
            .builds
            .received()
            .iter()
            .map(|c| c.force)
            .collect::<Vec<_>>(),
        [false]
    );
    // The device boots while the app and the driver build.
    let log = platform.log();
    assert_eq!(
        log[..2].iter().cloned().collect::<HashSet<_>>(),
        HashSet::from([
            "buildDriver".to_owned(),
            "boot id sim-1 in en_US".to_owned()
        ])
    );
    assert_eq!(
        log[2..],
        ["install App.app", "startDriver sim-1", "stopDriver"]
    );

    // The index: the run, from `runStarted` to the terminal entry, and each flow's result.
    let runs = SqliteRunRepository::new(engine.index().unwrap());
    let run = runs.run(&handle.run).await.unwrap().expect("the run");
    let started = entries
        .iter()
        .find(|e| summary(&e.event).starts_with("runStarted"))
        .unwrap();
    assert_eq!(run.status, RunStatus::Completed);
    assert_eq!(run.session_id, handle.session);
    assert_eq!(run.started_at, started.at);
    assert_eq!(run.finished_at, entries.last().map(|e| e.at));
    assert_eq!(run.setup.build.as_deref(), Some("0123456789abcdef"));
    assert_eq!(run.setup.environment, None);
    let results = runs.results(&handle.run).await.unwrap();
    assert_eq!(
        results
            .iter()
            .map(|r| r.flow_id.clone())
            .collect::<Vec<_>>(),
        ids(&["a.home", "b.next", "c.missing"])
    );
    assert_eq!(
        results.iter().map(|r| r.status).collect::<Vec<_>>(),
        [
            RunResultStatus::Passed,
            RunResultStatus::Passed,
            RunResultStatus::Failed
        ]
    );
    assert_eq!(
        runs.flow_text(results[0].version).await.unwrap().as_deref(),
        flows().get("a/home.flow.yaml").map(String::as_str)
    );

    // The evidence (D30), where the events say.
    for entry in &entries {
        if let SessionEvent::ArtifactCreated { path } = &entry.event
            && path != "driver.log"
        {
            assert!(
                handle.folder.artifacts().join(path).exists(),
                "{path} wasn't written"
            );
        }
    }
}

#[tokio::test]
async fn a_run_can_keep_its_session_in_another_directory() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let directory = support::folder();

    let handle = engine
        .start_run(
            &project,
            RunRequest {
                flows: ids(&["b.next"]),
                artifacts_directory: Some(directory.clone()),
                ..on_sim_1()
            },
        )
        .await
        .unwrap();
    collect(engine.events(&handle.session, 1).await).await;

    assert_eq!(handle.folder.path.parent(), Some(directory.as_path()));
    assert!(handle.folder.events().exists());
}

fn staging_run() -> RunRequest {
    RunRequest {
        flows: ids(&["d.staging"]),
        environment: Some("staging".to_owned()),
        ..on_sim_1()
    }
}

#[tokio::test]
async fn the_log_hides_the_environments_secrets() {
    let (engine, _, project) = set_up(Setup {
        staging: Some("SECRET_PIN=4321\n"),
        ..Setup::default()
    })
    .await;

    let handle = engine.start_run(&project, staging_run()).await.unwrap();
    let entries = collect(engine.events(&handle.session, 1).await).await;

    let failures: Vec<String> = entries
        .iter()
        .filter_map(|entry| match &entry.event {
            SessionEvent::RunFlowFinished { result } => {
                result.error.as_ref().map(|e| e.message.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(failures.len(), 1);
    assert!(
        failures
            .iter()
            .all(|m| m.contains("${secrets.PIN}") && !m.contains("4321"))
    );
    // The flow's own text has the value, as written: a flow's text is its version (D23).
    let text = fs::read_to_string(handle.folder.events()).unwrap();
    assert!(
        !text
            .lines()
            .filter(|line| !line.contains(r#""runStarted""#))
            .any(|line| line.contains("4321"))
    );
}

/// `XCTest` logs every text the driver types, so the driver's log hides the same values (#128).
#[tokio::test]
async fn the_drivers_log_hides_the_environments_secrets() {
    let (engine, _, project) = set_up(Setup {
        staging: Some("SECRET_PIN=4321\n"),
        typed: Some("4321"),
        ..Setup::default()
    })
    .await;

    let handle = engine.start_run(&project, staging_run()).await.unwrap();
    collect(engine.events(&handle.session, 1).await).await;

    let log = handle.folder.artifacts().join("driver.log");
    assert_eq!(
        fs::read_to_string(log).unwrap(),
        "Type '${secrets.PIN}' into Application\n"
    );
}

// Failing before the run

#[tokio::test]
async fn a_build_that_fails_ends_the_session_without_a_run() {
    let failure = CrampetError::new(Code::BuildFailed, "App didn't build").with_hint("See log");
    let (engine, platform, project) = set_up(Setup {
        build_failure: Some(failure.clone()),
        ..Setup::default()
    })
    .await;

    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    let entries = collect(engine.events(&handle.session, 1).await).await;

    assert_eq!(
        entries.last().map(|e| e.event.clone()),
        Some(SessionEvent::StateChanged {
            state: SessionState::Error,
            error: Some(failure)
        })
    );
    assert!(
        !summaries(&entries)
            .iter()
            .any(|s| s.starts_with("runStarted"))
    );
    assert!(!platform.log().iter().any(|c| c.starts_with("startDriver")));
    let runs = SqliteRunRepository::new(engine.index().unwrap());
    assert_eq!(runs.run(&handle.run).await.unwrap(), None);
}

#[tokio::test]
async fn a_run_that_cant_start_throws_and_leaves_no_session() {
    let cases = [
        (
            RunRequest {
                flows: ids(&["nope"]),
                ..on_sim_1()
            },
            Code::InvalidArguments,
        ),
        (
            RunRequest {
                tags: vec!["nope".to_owned()],
                ..on_sim_1()
            },
            Code::InvalidArguments,
        ),
        (
            RunRequest {
                environment: Some("prod".to_owned()),
                ..on_sim_1()
            },
            Code::InvalidArguments,
        ),
        (
            RunRequest {
                flows: ids(&["d.staging"]),
                ..on_sim_1()
            },
            Code::InvalidArguments,
        ),
        (
            RunRequest {
                flows: ids(&["e.vars"]),
                environment: Some("staging".to_owned()),
                ..on_sim_1()
            },
            Code::InvalidArguments,
        ),
        (
            RunRequest {
                heal: HealMode::Propose,
                ..on_sim_1()
            },
            Code::Unsupported,
        ),
        (RunRequest::default(), Code::ConfigInvalid),
    ];
    for (request, code) in cases {
        let (engine, platform, project) = set_up(Setup {
            extra_flows: BTreeMap::from([(
                "e/vars.flow.yaml".to_owned(),
                flow(
                    "e.vars",
                    r#"assertVisible: { selector: { text: "${vars.API_HOST}" } }"#,
                    None,
                ),
            )]),
            ..Setup::default()
        })
        .await;
        let description = format!("{request:?}");

        let error = engine.start_run(&project, request).await.unwrap_err();

        assert_eq!(error.code, code, "{description}: {error}");
        assert!(platform.builds.received().is_empty() && platform.log().is_empty());
        assert!(!engine.configuration().store.join("projects").exists());
    }
}

// Events

#[tokio::test]
async fn events_replay_from_a_number() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let handle = engine
        .start_run(
            &project,
            RunRequest {
                flows: ids(&["b.next"]),
                ..on_sim_1()
            },
        )
        .await
        .unwrap();
    let all = collect(engine.events(&handle.session, 1).await).await;

    let replayed = collect(engine.events(&handle.session, 4).await).await;

    assert_eq!(replayed, all[3..]);
    assert_eq!(
        replayed,
        EventLog::<SessionEvent>::entries(&handle.folder.events(), 4).unwrap()
    );
}

#[tokio::test]
async fn followers_get_every_entry_once_in_order() {
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();

    // Both join while the build waits: one from the start, one from the second entry.
    let from_start = engine.events(&handle.session, 1).await;
    let from_second = engine.events(&handle.session, 2).await;
    platform.builds.release();
    let (first, second) = tokio::join!(collect(from_start), collect(from_second));

    let logged = EventLog::<SessionEvent>::entries(&handle.folder.events(), 1).unwrap();
    assert_eq!(first, logged);
    assert_eq!(second, logged[1..]);
    assert_eq!(
        first.last().map(|e| e.event.clone()),
        Some(SessionEvent::state_changed(SessionState::Completed))
    );
}

// Ended sessions (#121)

#[tokio::test]
async fn an_ended_session_is_let_go_with_its_secrets() {
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        staging: Some("SECRET_PIN=4321\n"),
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, staging_run()).await.unwrap();
    // The build waits, so the session is still running here.
    let Some(StartedSession::Running(session)) = engine.started_session(&handle.session) else {
        panic!("The session isn't running");
    };
    assert!(session.upgrade().is_some());

    platform.builds.release();
    collect(engine.events(&handle.session, 1).await).await;

    // Its stream ends once the engine has let go; the session's own task lets go just after.
    let Some(StartedSession::Ended(folder)) = engine.started_session(&handle.session) else {
        panic!("The session isn't ended");
    };
    assert_eq!(folder, handle.folder.path);
    for _ in 0..200 {
        if session.upgrade().is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(session.upgrade().is_none());
}

#[tokio::test]
async fn an_ended_sessions_events_are_replayed_from_its_log() {
    // A build that fails leaves no run in the index: the replay can't come from there.
    let failure = CrampetError::new(Code::BuildFailed, "App didn't build");
    let (engine, _, project) = set_up(Setup {
        build_failure: Some(failure.clone()),
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    let live = collect(engine.events(&handle.session, 1).await).await;
    assert!(!engine.is_running_any());

    let replayed = collect(engine.events(&handle.session, 1).await).await;
    let from_third = collect(engine.events(&handle.session, 3).await).await;

    assert_eq!(replayed, live);
    assert_eq!(
        replayed,
        EventLog::<SessionEvent>::entries(&handle.folder.events(), 1).unwrap()
    );
    assert_eq!(
        replayed.last().map(|e| e.event.clone()),
        Some(SessionEvent::StateChanged {
            state: SessionState::Error,
            error: Some(failure)
        })
    );
    assert_eq!(from_third, live[2..]);
    // Not in the index either, so only the engine knows its folder.
    engine.evidence(&handle.session).await.unwrap();
}

// Cancelling

/// A driver whose screen never comes: a step waits until it's cancelled.
struct HangingDriver;

#[async_trait]
impl ScreenOnlyDriver for HangingDriver {
    async fn snapshot(&self, _: &str, _: u64, _: bool) -> Result<Snapshot, CrampetError> {
        tokio::time::sleep(Duration::from_hours(1)).await;
        Err(CrampetError::new(Code::Internal, "cancelled"))
    }

    async fn act(
        &self,
        _: &ElementAction,
        _: &ElementTarget,
        _: &str,
        _: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        Err(CrampetError::new(Code::Internal, "cancelled"))
    }
}

#[tokio::test]
async fn cancelling_mid_step_stops_the_driver_and_ends_the_run_cancelled() {
    let (engine, platform, project) = set_up(Setup {
        ui: Some(ui_driver(&Arc::new(HangingDriver))),
        ..Setup::default()
    })
    .await;
    let handle = engine
        .start_run(
            &project,
            RunRequest {
                flows: ids(&["b.next"]),
                ..on_sim_1()
            },
        )
        .await
        .unwrap();

    let mut entries = Vec::new();
    let mut stream = engine.events(&handle.session, 1).await;
    let run = async {
        while let Some(entry) = stream.next().await {
            let entry = entry.unwrap();
            if matches!(entry.event, SessionEvent::RunStepStarted { .. }) {
                engine.cancel(&handle.session).await;
            }
            entries.push(entry);
        }
    };
    tokio::time::timeout(Duration::from_mins(1), run)
        .await
        .unwrap();

    assert_eq!(
        entries.last().map(|e| e.event.clone()),
        Some(SessionEvent::state_changed(SessionState::Cancelled))
    );
    assert!(
        !summaries(&entries)
            .iter()
            .any(|s| s.starts_with("finished"))
    );
    assert!(platform.log().contains(&"stopDriver".to_owned()));
    let runs = SqliteRunRepository::new(engine.index().unwrap());
    let run = runs.run(&handle.run).await.unwrap().expect("the run");
    assert_eq!(run.status, RunStatus::Cancelled);
    assert_eq!(run.finished_at, entries.last().map(|e| e.at));
    assert_eq!(runs.results(&handle.run).await.unwrap(), Vec::new());
}

#[tokio::test]
async fn cancelling_an_ended_session_changes_nothing() {
    let (engine, _, project) = set_up(Setup::default()).await;
    let handle = engine
        .start_run(
            &project,
            RunRequest {
                flows: ids(&["b.next"]),
                ..on_sim_1()
            },
        )
        .await
        .unwrap();
    let entries = collect(engine.events(&handle.session, 1).await).await;

    assert!(!engine.is_running_any());

    engine.cancel(&handle.session).await;

    assert_eq!(
        collect(engine.events(&handle.session, 1).await).await,
        entries
    );
}

#[tokio::test]
async fn a_run_warns_about_the_flows_its_flows_call() {
    let (engine, _, project) = set_up(Setup {
        extra_flows: BTreeMap::from([(
            "e/caller.flow.yaml".to_owned(),
            "crampet: 0
id: e.caller
name: Caller
intent: Go to the next screen through Home
steps:
  - id: s1
    intent: Go through Home
    runFlow: { ref: a.home }
"
            .to_owned(),
        )]),
        ..Setup::default()
    })
    .await;

    let handle = engine
        .start_run(
            &project,
            RunRequest {
                flows: ids(&["e.caller"]),
                ..on_sim_1()
            },
        )
        .await
        .unwrap();
    let entries = collect(engine.events(&handle.session, 1).await).await;

    // `e.caller` passes the lint by calling `a.home`, so `a.home`'s own warning has to show (O9).
    assert_eq!(
        summaries(&entries)
            .into_iter()
            .filter(|s| s.starts_with("warning"))
            .collect::<Vec<_>>(),
        [NO_ASSERTION]
    );
}
