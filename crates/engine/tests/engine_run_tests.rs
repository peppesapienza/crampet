//! Run sessions on a fake platform: the state machine, what's logged,
//! indexed and kept as evidence, replaying and following the log, and cancelling.
//! `theEngineKeepsOnlyTheLastEndedSessionsFolders` is in the engine's `started` module.

mod support;

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{ActionOutcome, ElementAction, ElementTarget, Snapshot};
use crampet_device_test_support::{ScreenOnlyDriver, ScriptedDriver, stacking, ui_driver};
use crampet_engine::Engine;
use crampet_engine::RunOutcome;
use crampet_engine::RunRequest;
use crampet_engine::StartedSession;
use crampet_engine::progress::{RunProgress, Verdict};
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};

use crampet_execution::{HealMode, RunRepository, RunResultStatus, RunStatus};
use crampet_persistence::{EventLog, SqliteRunRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use crampet_projects::Project;
use support::runs::{Foreground, HangingDriver, Setup, flow, flows, on_sim_1, screens, set_up};
use support::{
    CallLog, FakePlatform, Restarts, Stops, assert_nothing_left_running, collect, summary,
};

const NO_ASSERTION: &str = "warning a/home.flow.yaml: Nothing is asserted after `s2`, the last \
                            action: the flow passes whatever it did";

fn ids(raw: &[&str]) -> Vec<FlowId> {
    raw.iter().map(|id| FlowId::new(*id)).collect()
}

fn summaries(entries: &[SessionEntry]) -> Vec<String> {
    entries.iter().map(|entry| summary(&entry.event)).collect()
}

// A run

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "one run, checked step by step")]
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
    // The device boots while the app and the driver build, and the driver starts, once both are
    // there, while the app installs.
    let log = platform.log();
    assert_eq!(
        log[..4].iter().cloned().collect::<HashSet<_>>(),
        HashSet::from([
            "buildDriver".to_owned(),
            "boot id sim-1 in en_US".to_owned(),
            "install App.app".to_owned(),
            "startDriver sim-1".to_owned()
        ])
    );
    let position = |call: &str| log.iter().position(|logged| logged == call).unwrap();
    assert!(position("startDriver sim-1") > position("buildDriver"));
    assert!(position("startDriver sim-1") > position("boot id sim-1 in en_US"));
    assert_eq!(log[4], "stopDriver");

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
    assert_nothing_left_running(&platform.log());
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

// Preparing the device: the driver starts while the app builds and installs

/// Waits until the fakes have logged `call`.
async fn until_logged(platform: &support::FakePlatform, call: &str) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while !platform.log().iter().any(|logged| logged == call) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{call} wasn't logged: {:?}", platform.log()));
}

/// The error the session ended with, once it has ended.
async fn ended_with(
    engine: &crampet_engine::Engine,
    handle: &crampet_engine::RunHandle,
) -> SessionState {
    let entries = collect(engine.events(&handle.session, 1).await).await;
    match entries.last().map(|entry| entry.event.clone()) {
        Some(SessionEvent::StateChanged { state, error }) => {
            ENDED_ERROR.with(|cell| *cell.borrow_mut() = error);
            state
        }
        other => panic!("{other:?}"),
    }
}

thread_local! {
    static ENDED_ERROR: std::cell::RefCell<Option<CrampetError>> = const { std::cell::RefCell::new(None) };
}

fn ended_error() -> Option<CrampetError> {
    ENDED_ERROR.with(|cell| cell.borrow().clone())
}

#[tokio::test]
async fn the_driver_starts_while_the_app_is_still_building() {
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();

    until_logged(&platform, "startDriver sim-1").await;
    assert!(!platform.log().iter().any(|c| c.starts_with("install")));
    platform.builds.release();

    assert_eq!(ended_with(&engine, &handle).await, SessionState::Completed);
    let log = platform.log();
    let position = |call: &str| log.iter().position(|c| c == call).unwrap();
    assert!(position("startDriver sim-1") < position("install App.app"));
}

#[tokio::test]
async fn the_states_are_still_building_then_preparing_the_device() {
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    until_logged(&platform, "startDriver sim-1").await;
    platform.builds.release();

    let entries = collect(engine.events(&handle.session, 1).await).await;
    let states: Vec<_> = summaries(&entries)
        .into_iter()
        .filter(|s| s.starts_with("state"))
        .collect();
    assert_eq!(
        states,
        [
            "state queued",
            "state building",
            "state preparingDevice",
            "state executing",
            "state completed"
        ]
    );
}

#[tokio::test]
async fn a_build_that_fails_after_the_driver_is_up_stops_the_driver() {
    let failure = CrampetError::new(Code::BuildFailed, "App didn't build");
    let (engine, platform, project) = set_up(Setup {
        build_failure: Some(failure.clone()),
        gated: true,
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    until_logged(&platform, "startDriver sim-1").await;
    platform.builds.release();

    assert_eq!(ended_with(&engine, &handle).await, SessionState::Error);
    assert_eq!(ended_error(), Some(failure));
    assert_nothing_left_running(&platform.log());
    assert!(!platform.log().iter().any(|c| c.starts_with("install")));
}

#[tokio::test]
async fn a_build_that_fails_while_the_driver_starts_stops_it() {
    let failure = CrampetError::new(Code::BuildFailed, "App didn't build");
    let (engine, platform, project) = set_up(Setup {
        build_failure: Some(failure.clone()),
        gated: true,
        ..Setup::default()
    })
    .await;
    platform.drivers.hold_start();
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    until_logged(&platform, "startDriver sim-1").await;
    platform.builds.release();

    assert_eq!(ended_with(&engine, &handle).await, SessionState::Error);
    assert_eq!(ended_error(), Some(failure));
    assert_nothing_left_running(&platform.log());
}

#[tokio::test]
async fn the_builds_error_comes_before_the_driver_starts() {
    let failure = CrampetError::new(Code::BuildFailed, "App didn't build");
    let (engine, platform, project) = set_up(Setup {
        build_failure: Some(failure.clone()),
        gated: true,
        ..Setup::default()
    })
    .await;
    platform
        .drivers
        .fail_start(CrampetError::new(Code::DriverStartFailed, "no driver"));
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    until_logged(&platform, "startDriver sim-1").await;
    platform.builds.release();

    assert_eq!(ended_with(&engine, &handle).await, SessionState::Error);
    assert_eq!(ended_error(), Some(failure));
}

/// The build never ends: a run on a device another session has doesn't wait for it (#371).
#[tokio::test]
async fn a_device_in_use_fails_the_run_without_waiting_for_the_build() {
    let failure = CrampetError::new(Code::DeviceUnavailable, "iPhone 17 is in use");
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        ..Setup::default()
    })
    .await;
    platform.device.fail_boot(failure.clone());
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();

    assert_eq!(ended_with(&engine, &handle).await, SessionState::Error);
    assert_eq!(ended_error(), Some(failure));
    assert!(
        !platform
            .log()
            .iter()
            .any(|call| call.starts_with("startDriver") || call.starts_with("install")),
        "{:?}",
        platform.log()
    );
}

#[tokio::test]
async fn an_install_that_fails_stops_a_driver_that_is_up_or_starting() {
    for holding in [false, true] {
        let failure = CrampetError::new(Code::ProcessFailed, "no install");
        let (engine, platform, project) = set_up(Setup::default()).await;
        platform.device.fail_install(failure.clone());
        if holding {
            platform.drivers.hold_start();
        }
        let handle = engine.start_run(&project, on_sim_1()).await.unwrap();

        assert_eq!(ended_with(&engine, &handle).await, SessionState::Error);
        assert_eq!(ended_error(), Some(failure), "holding: {holding}");
        assert_nothing_left_running(&platform.log());
    }
}

#[tokio::test]
async fn the_installs_error_comes_before_the_driver_starts() {
    let failure = CrampetError::new(Code::ProcessFailed, "no install");
    let (engine, platform, project) = set_up(Setup::default()).await;
    platform.device.hold_install();
    platform.device.fail_install(failure.clone());
    platform
        .drivers
        .fail_start(CrampetError::new(Code::DriverStartFailed, "no driver"));
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    until_logged(&platform, "startDriver sim-1").await;
    // The driver's start has failed; the install, which would have come first, still decides.
    tokio::time::sleep(Duration::from_millis(100)).await;
    platform.device.release_install();

    assert_eq!(ended_with(&engine, &handle).await, SessionState::Error);
    assert_eq!(ended_error(), Some(failure));
}

#[tokio::test]
async fn a_driver_that_fails_to_start_ends_the_run() {
    let failure = CrampetError::new(Code::DriverStartFailed, "no driver");
    let (engine, platform, project) = set_up(Setup::default()).await;
    platform.drivers.fail_start(failure.clone());
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();

    assert_eq!(ended_with(&engine, &handle).await, SessionState::Error);
    assert_eq!(ended_error(), Some(failure));
}

#[tokio::test]
async fn cancelling_while_the_driver_is_up_and_the_app_builds_stops_it() {
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    until_logged(&platform, "startDriver sim-1").await;
    // Up: the fake's start returns at once.
    tokio::time::sleep(Duration::from_millis(100)).await;
    engine.cancel(&handle.session).await;

    assert_eq!(ended_with(&engine, &handle).await, SessionState::Cancelled);
    assert!(platform.log().contains(&"stopDriver".to_owned()));
    assert_nothing_left_running(&platform.log());
}

#[tokio::test]
async fn cancelling_while_the_driver_starts_stops_it() {
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        ..Setup::default()
    })
    .await;
    platform.drivers.hold_start();
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    until_logged(&platform, "startDriver sim-1").await;
    engine.cancel(&handle.session).await;

    assert_eq!(ended_with(&engine, &handle).await, SessionState::Cancelled);
    assert_nothing_left_running(&platform.log());
}

/// The first flow's `clearState` is the preparation's install; a later flow's is its own.
#[tokio::test]
async fn a_run_that_starts_with_no_data_installs_the_app_once() {
    let clean = |id: &str, clears_state: bool| {
        format!(
            "crampet: 0\nid: {id}\nname: Clean\nintent: Start with no data\npreconditions:\n  \
             launchApp: {{ clearState: {clears_state} }}\nsteps:\n  - id: s1\n    intent: Home shows\n    \
             assertVisible: {{ selector: {{ id: \"home.title\" }} }}\n"
        )
    };
    let cases: [(&[&str], &[&str]); 3] = [
        (&["d.clean"], &["uninstall", "install"]),
        (
            &["d.clean", "e.clean"],
            &["uninstall", "install", "uninstall", "install"],
        ),
        (
            &["c.keeps", "d.clean"],
            &["install", "uninstall", "install"],
        ),
    ];
    for (flows, expected) in cases {
        let scripted = Arc::new(ScriptedDriver::new(screens()));
        let (engine, platform, project) = set_up(Setup {
            ui: Some(ui_driver(&Arc::new(Foreground(scripted)))),
            extra_flows: [("c.keeps", false), ("d.clean", true), ("e.clean", true)]
                .into_iter()
                .map(|(id, clears)| (format!("{id}.flow.yaml"), clean(id, clears)))
                .collect(),
            ..Setup::default()
        })
        .await;
        let request = RunRequest {
            flows: flows.iter().map(|id| FlowId::new(*id)).collect(),
            ..on_sim_1()
        };

        let handle = engine.start_run(&project, request).await.unwrap();
        let entries = collect(engine.events(&handle.session, 1).await).await;

        let passed = entries
            .iter()
            .filter(|entry| summary(&entry.event).ends_with("clean passed"))
            .count();
        assert_eq!(
            passed,
            flows.iter().filter(|id| id.ends_with("clean")).count()
        );
        let log = platform.log();
        let installs: Vec<&str> = log
            .iter()
            .filter(|call| call.contains("install"))
            .map(|call| call.split(' ').next().unwrap())
            .collect();
        assert_eq!(installs, expected, "{flows:?}");
    }
}

// A driver that stops during a flow (D86)

/// Flows that pass on the first screen, `t.1` to `t.<count>`.
async fn set_up_titles(count: usize) -> (Engine, FakePlatform, Project, RunRequest) {
    let titles = (1..=count).map(|n| {
        let assertion = r#"assertVisible: { selector: { id: "home.title" } }"#;
        (
            format!("t/{n}.flow.yaml"),
            flow(&format!("t.{n}"), assertion, None),
        )
    });
    let (engine, platform, project) = set_up(Setup {
        extra_flows: titles.collect(),
        ..Setup::default()
    })
    .await;
    let request = RunRequest {
        flows: (1..=count).map(|n| FlowId::new(format!("t.{n}"))).collect(),
        ..on_sim_1()
    };
    (engine, platform, project, request)
}

async fn run_to_end(engine: &Engine, project: &Project, request: RunRequest) -> Vec<SessionEntry> {
    let handle = engine.start_run(project, request).await.unwrap();
    collect(engine.events(&handle.session, 1).await).await
}

/// The flows' ends, the warnings, the driver logs and the run's end, in order.
fn story(entries: &[SessionEntry]) -> Vec<String> {
    let mut story = summaries(entries);
    story.retain(|line| {
        ["finished", "warning The driver", "artifact driver"]
            .iter()
            .any(|start| line.starts_with(start))
    });
    story.push(summaries(entries).pop().unwrap());
    story
}

fn driver_calls(platform: &FakePlatform) -> Vec<String> {
    let mut log = platform.log();
    log.retain(|call| call.contains("Driver") && call != "buildDriver");
    log
}

const STARTED: &str = "startDriver sim-1";

#[tokio::test]
async fn a_driver_that_stops_costs_one_flow_and_the_run_goes_on() {
    let (engine, platform, project, request) = set_up_titles(3).await;
    platform.drivers.stop_in_use(Stops::Exiting, 1);

    let entries = run_to_end(&engine, &project, request).await;

    assert_eq!(
        story(&entries),
        [
            "artifact driver.log",
            "finished t.1 error",
            "warning The driver stopped during `t.1`; starting it again",
            "artifact driver-2.log",
            "finished t.2 passed",
            "finished t.3 passed",
            "state completed",
        ]
    );
    assert_eq!(
        driver_calls(&platform),
        [STARTED, "stopDriver", STARTED, "stopDriver"]
    );
}

#[tokio::test]
async fn a_driver_that_only_stops_answering_is_started_again_too() {
    let (engine, platform, project, request) = set_up_titles(2).await;
    platform.drivers.stop_in_use(Stops::NotAnswering, 1);

    let entries = run_to_end(&engine, &project, request).await;

    assert!(story(&entries).contains(&"finished t.2 passed".to_owned()));
    assert_eq!(
        driver_calls(&platform),
        [STARTED, "stopDriver", STARTED, "stopDriver"]
    );
}

#[tokio::test]
async fn a_run_ends_when_its_driver_stops_after_starting_again_three_times() {
    let (engine, platform, project, request) = set_up_titles(5).await;
    platform.drivers.stop_in_use(Stops::Exiting, usize::MAX);

    let entries = run_to_end(&engine, &project, request).await;

    assert_eq!(
        summaries(&entries).last().unwrap(),
        "state error DRIVER_UNAVAILABLE"
    );
    let finished = story(&entries)
        .into_iter()
        .filter(|line| line.starts_with("finished"))
        .collect::<Vec<_>>();
    assert_eq!(finished.len(), 4, "{finished:?}");
    assert_eq!(driver_calls(&platform), [STARTED, "stopDriver"].repeat(4));
}

#[tokio::test]
async fn a_driver_that_stops_during_the_last_flow_isnt_started_again() {
    let (engine, platform, project, request) = set_up_titles(1).await;
    platform.drivers.stop_in_use(Stops::Exiting, 1);

    let entries = run_to_end(&engine, &project, request).await;

    assert_eq!(
        story(&entries),
        [
            "artifact driver.log",
            "finished t.1 error",
            "warning The driver stopped during `t.1`",
            "state completed",
        ]
    );
    assert_eq!(driver_calls(&platform), [STARTED, "stopDriver"]);
}

#[tokio::test]
async fn a_driver_that_doesnt_start_again_ends_the_run_with_its_error() {
    let (engine, platform, project, request) = set_up_titles(2).await;
    platform.drivers.stop_in_use(Stops::Exiting, 1);
    let failure = CrampetError::new(Code::DriverStartFailed, "No driver");
    platform.drivers.on_restart(Restarts::Fail(failure));

    let entries = run_to_end(&engine, &project, request).await;

    assert_eq!(
        summaries(&entries).last().unwrap(),
        "state error DRIVER_START_FAILED"
    );
}

#[tokio::test]
async fn a_run_cancelled_while_its_driver_starts_again_leaves_no_driver() {
    let (engine, platform, project, request) = set_up_titles(2).await;
    platform.drivers.stop_in_use(Stops::Exiting, 1);
    platform.drivers.on_restart(Restarts::Hang);
    let handle = engine.start_run(&project, request).await.unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        while driver_calls(&platform).len() < 3 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    engine.cancel(&handle.session).await;

    let entries = collect(engine.events(&handle.session, 1).await).await;
    assert_eq!(summaries(&entries).last().unwrap(), "state cancelled");
    assert_eq!(
        driver_calls(&platform),
        [STARTED, "stopDriver", STARTED, "abortDriverStart"]
    );
}

// Retries (D85)

/// Home's title shows once the app has been installed more than `installs` times: the run
/// installs it once, then each retry again. With `hangs_instead`, a retry never gets a screen.
struct TitleAfter {
    installs: usize,
    hangs_instead: bool,
    calls: Arc<OnceLock<Arc<CallLog>>>,
}

#[async_trait]
impl ScreenOnlyDriver for TitleAfter {
    async fn snapshot(&self, _: &str, generation: u64, _: bool) -> Result<Snapshot, CrampetError> {
        let installs = self.calls.get().map_or(0, |calls| {
            let entries = calls.entries();
            entries.iter().filter(|c| c.starts_with("install")).count()
        });
        if self.hangs_instead && installs > 1 {
            std::future::pending::<()>().await;
        }
        let title = (installs > self.installs).then(|| screens().remove(0).remove(0));
        Ok(stacking(title.as_slice(), &[], generation))
    }

    async fn act(
        &self,
        _: &ElementAction,
        _: &ElementTarget,
        _: &str,
        _: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        Err(CrampetError::new(Code::Internal, "Nothing to act on"))
    }
}

/// A run of the flow `t.1`, which fails until its app has been installed `installs` more times.
async fn set_up_flaky(installs: usize, hangs_instead: bool) -> (Engine, Project) {
    let calls = Arc::new(OnceLock::new());
    let driver = TitleAfter {
        installs,
        hangs_instead,
        calls: Arc::clone(&calls),
    };
    let assertion = r#"assertVisible: { selector: { id: "home.title" } }"#;
    let (engine, platform, project) = set_up(Setup {
        ui: Some(ui_driver(&Arc::new(driver))),
        extra_flows: BTreeMap::from([("t/1.flow.yaml".to_owned(), flow("t.1", assertion, None))]),
        ..Setup::default()
    })
    .await;
    let _ = calls.set(platform.calls());
    (engine, project)
}

fn retrying(retries: u32) -> RunRequest {
    RunRequest {
        flows: ids(&["t.1"]),
        retries: Some(retries),
        ..on_sim_1()
    }
}

fn progress_of(entries: &[SessionEntry]) -> RunProgress {
    let mut progress = RunProgress::new();
    for entry in entries {
        progress.apply(entry);
    }
    progress
}

fn finished(entries: &[SessionEntry]) -> Vec<String> {
    let mut lines = summaries(entries);
    lines.retain(|line| line.starts_with("finished"));
    lines
}

#[tokio::test]
async fn a_flow_that_fails_and_then_passes_is_flaky_and_the_run_passes() {
    let (engine, project) = set_up_flaky(1, false).await;

    let entries = run_to_end(&engine, &project, retrying(3)).await;

    assert_eq!(
        finished(&entries),
        ["finished t.1 failed", "finished t.1 flaky"]
    );
    let progress = progress_of(&entries);
    assert_eq!(progress.outcome(), RunOutcome::Passed);
    assert_eq!(progress.flows.len(), 1);
    assert_eq!(progress.flows[0].attempt, 2);
    let artifacts = summaries(&entries);
    assert!(artifacts.contains(&"artifact t.1/divergence.snapshot.json".to_owned()));
    assert!(artifacts.contains(&"artifact t.1@2/001-s1.snapshot.json".to_owned()));
    let sessions = engine.sessions(&project, 1).await.unwrap();
    let statuses: Vec<_> = sessions[0].flows.iter().map(|f| f.status).collect();
    assert_eq!(statuses, [RunResultStatus::Flaky]);
}

#[tokio::test]
async fn a_flaky_flow_leaves_nothing_to_heal() {
    let (engine, project) = set_up_flaky(1, false).await;

    let run = engine.start_run(&project, retrying(1)).await.unwrap();
    collect(engine.events(&run.session, 1).await).await;

    let requests = engine.heal_requests(&project, &run.run).await.unwrap();
    assert!(requests.is_empty(), "{requests:?}");
}

#[tokio::test]
async fn a_flow_still_failing_after_its_last_retry_is_failed() {
    let (engine, project) = set_up_flaky(usize::MAX, false).await;

    let entries = run_to_end(&engine, &project, retrying(2)).await;

    assert_eq!(finished(&entries), ["finished t.1 failed"; 3]);
    let progress = progress_of(&entries);
    assert_eq!(progress.outcome(), RunOutcome::Failed);
    assert_eq!(progress.count(RunResultStatus::Failed), 1);
    assert_eq!(
        progress.flows[0].evidence(),
        [
            "t.1@3/divergence.snapshot.json",
            "t.1@3/divergence.png",
            "t.1@3/"
        ]
    );
}

#[tokio::test]
async fn crampet_yaml_asks_for_retries_and_without_them_a_flow_runs_once() {
    // The third install is the second run's retry.
    let (engine, project) = set_up_flaky(2, false).await;
    let request = RunRequest {
        retries: None,
        ..retrying(0)
    };
    let once = run_to_end(&engine, &project, request.clone()).await;
    assert_eq!(finished(&once), ["finished t.1 failed"]);

    let file = project.root.join(".crampet/crampet.yaml");
    let mut yaml = fs::read_to_string(&file).unwrap();
    yaml.push_str("defaults: { retries: 1 }\n");
    fs::write(&file, yaml).unwrap();
    let project = engine.open_project(&project.root).await.unwrap();
    let retried = run_to_end(&engine, &project, request).await;

    assert_eq!(
        finished(&retried),
        ["finished t.1 failed", "finished t.1 flaky"]
    );
}

#[tokio::test]
async fn a_run_cancelled_during_a_retry_keeps_the_first_failure() {
    let (engine, project) = set_up_flaky(usize::MAX, true).await;
    let handle = engine.start_run(&project, retrying(1)).await.unwrap();
    let mut stream = engine.events(&handle.session, 1).await;
    let mut entries = Vec::new();
    let mut starts = 0;
    while let Some(entry) = stream.next().await {
        let entry = entry.unwrap();
        if matches!(entry.event, SessionEvent::RunStepStarted { .. }) {
            starts += 1;
            if starts == 2 {
                engine.cancel(&handle.session).await;
            }
        }
        entries.push(entry);
    }

    let progress = progress_of(&entries);
    assert_eq!(progress.outcome(), RunOutcome::Cancelled);
    assert!(matches!(
        &progress.verdicts()[..],
        [Verdict::Finished(flow, result)]
            if flow.attempt == 1 && result.status == RunResultStatus::Failed
    ));
}
