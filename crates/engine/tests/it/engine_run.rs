//! Run sessions on a fake platform: the state machine, what's logged, indexed and kept as
//! evidence, following the log, preparing the device, and cancelling.

use crate::support;

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{ActionOutcome, ElementAction, ElementTarget, Snapshot};
use crampet_device_test_support::{ScreenOnlyDriver, ScriptedDriver, stacking, ui_driver};
use crampet_engine::RunOutcome;
use crampet_engine::progress::{RunProgress, Verdict};
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};
use crampet_engine::{Engine, RunRequest, StartedSession};

use crampet_execution::{RunRepository, RunResultStatus, RunStatus};
use crampet_persistence::{EventLog, SqliteRunRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use crampet_projects::Project;
use support::runs::{
    Foreground, HangingDriver, Setup, end_of, flow, flows, on_sim_1, only, run_to_end, screens,
    set_up,
};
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

fn staging_run() -> RunRequest {
    RunRequest {
        environment: Some("staging".to_owned()),
        ..only("d.staging")
    }
}

/// Waits until the fakes have logged `call`.
async fn until_logged(platform: &FakePlatform, call: &str) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while !platform.log().iter().any(|logged| logged == call) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{call} wasn't logged: {:?}", platform.log()));
}

// A run

#[tokio::test]
async fn a_run_logs_its_states_steps_and_evidence_in_order() {
    // Given a project with passing, failing and staging-only flows
    let (engine, platform, project) = set_up(Setup::default()).await;

    // When every flow runs
    let (handle, entries) = run_to_end(&engine, &project, on_sim_1()).await;

    // Then the staging flow is left out
    assert_eq!(handle.flows, ids(&["a.home", "b.next", "c.missing"]));
    let skipped: Vec<_> = handle.skipped.iter().map(|s| s.flow.clone()).collect();
    assert_eq!(skipped, ids(&["d.staging"]));

    // Then the log tells the run in order, numbered from 1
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
    let numbers: Vec<u64> = entries.iter().map(|e| e.seq).collect();
    assert_eq!(numbers, (1..=entries.len() as u64).collect::<Vec<_>>());

    // Then the evidence is where the events say (D30), and the build wasn't forced
    for entry in &entries {
        if let SessionEvent::ArtifactCreated { path } = &entry.event
            && path != "driver.log"
        {
            let file = handle.folder.artifacts().join(path);
            assert!(file.exists(), "{path} wasn't written");
        }
    }
    let forced: Vec<bool> = platform.builds.received().iter().map(|c| c.force).collect();
    assert_eq!(forced, [false]);
}

#[tokio::test]
async fn a_run_is_indexed_with_each_flows_result_and_the_text_it_ran() {
    // Given a project
    let (engine, _, project) = set_up(Setup::default()).await;

    // When every flow runs
    let (handle, entries) = run_to_end(&engine, &project, on_sim_1()).await;

    // Then the run spans `runStarted` to the terminal entry
    let runs = SqliteRunRepository::new(engine.index().unwrap());
    let run = runs.run(&handle.run).await.unwrap().expect("the run");
    let started = entries
        .iter()
        .find(|e| matches!(e.event, SessionEvent::RunStarted { .. }))
        .unwrap();
    assert_eq!(run.status, RunStatus::Completed);
    assert_eq!(run.session_id, handle.session);
    assert_eq!(run.started_at, started.at);
    assert_eq!(run.finished_at, entries.last().map(|e| e.at));
    assert_eq!(run.setup.build.as_deref(), Some("0123456789abcdef"));
    assert_eq!(run.setup.environment, None);

    // Then each flow has its result, and the flow's text is its version
    let results = runs.results(&handle.run).await.unwrap();
    let outcomes: Vec<_> = results
        .iter()
        .map(|r| (r.flow_id.to_string(), r.status))
        .collect();
    assert_eq!(
        outcomes,
        [
            ("a.home".to_owned(), RunResultStatus::Passed),
            ("b.next".to_owned(), RunResultStatus::Passed),
            ("c.missing".to_owned(), RunResultStatus::Failed),
        ]
    );
    assert_eq!(
        runs.flow_text(results[0].version).await.unwrap().as_deref(),
        flows().get("a/home.flow.yaml").map(String::as_str)
    );
}

/// `XCTest` logs every text the driver types, so the driver's log hides the same values (#128).
#[tokio::test]
async fn a_run_hides_the_environments_secrets_from_its_log_and_the_drivers() {
    // Given a secret that a step's failure and the driver's log would show
    let (engine, _, project) = set_up(Setup {
        staging: Some("SECRET_PIN=4321\n"),
        typed: Some("4321"),
        ..Setup::default()
    })
    .await;

    // When the staging flow runs and fails
    let (handle, entries) = run_to_end(&engine, &project, staging_run()).await;

    // Then the failure names the secret instead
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
    assert!(failures[0].contains("${secrets.PIN}") && !failures[0].contains("4321"));

    // Then only the flow's own text has the value, as written: it's the flow's version (D23)
    let text = fs::read_to_string(handle.folder.events()).unwrap();
    let mut others = text
        .lines()
        .filter(|line| !line.contains(r#""runStarted""#));
    assert!(!others.any(|line| line.contains("4321")));

    // Then the driver's log hides it too
    let log = handle.folder.artifacts().join("driver.log");
    assert_eq!(
        fs::read_to_string(log).unwrap(),
        "Type '${secrets.PIN}' into Application\n"
    );
}

#[tokio::test]
async fn a_run_warns_about_the_flows_its_flows_call() {
    // Given a flow that passes the lint only by calling `a.home`
    let caller = "crampet: 0
id: e.caller
name: Caller
intent: Go to the next screen through Home
steps:
  - id: s1
    intent: Go through Home
    runFlow: { ref: a.home }
";
    let (engine, _, project) = set_up(Setup {
        extra_flows: BTreeMap::from([("e/caller.flow.yaml".to_owned(), caller.to_owned())]),
        ..Setup::default()
    })
    .await;

    // When it runs
    let (_, entries) = run_to_end(&engine, &project, only("e.caller")).await;

    // Then `a.home`'s own warning shows (O9)
    let mut warnings = summaries(&entries);
    warnings.retain(|s| s.starts_with("warning"));
    assert_eq!(warnings, [NO_ASSERTION]);
}

// Failing before the run

#[tokio::test]
async fn a_build_that_fails_ends_the_session_without_a_run() {
    // Given a build that fails
    let failure = CrampetError::new(Code::BuildFailed, "App didn't build").with_hint("See log");
    let (engine, platform, project) = set_up(Setup {
        build_failure: Some(failure.clone()),
        ..Setup::default()
    })
    .await;

    // When a run starts
    let (handle, entries) = run_to_end(&engine, &project, on_sim_1()).await;

    // Then the session ends with the build's error and no run
    assert_eq!(end_of(&entries), (SessionState::Error, Some(failure)));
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
async fn a_run_that_cant_start_is_refused_and_leaves_no_session() {
    let flows_of = |name: &str| RunRequest {
        flows: ids(&[name]),
        ..on_sim_1()
    };
    let environment = |name: &str, request: RunRequest| RunRequest {
        environment: Some(name.to_owned()),
        ..request
    };
    let cases = [
        ("an unknown flow", flows_of("nope"), Code::InvalidArguments),
        (
            "a tag nothing has",
            RunRequest {
                tags: vec!["nope".to_owned()],
                ..on_sim_1()
            },
            Code::InvalidArguments,
        ),
        (
            "an undeclared environment",
            environment("prod", on_sim_1()),
            Code::InvalidArguments,
        ),
        (
            "a staging flow without staging",
            flows_of("d.staging"),
            Code::InvalidArguments,
        ),
        (
            "a variable with no value",
            environment("staging", flows_of("e.vars")),
            Code::InvalidArguments,
        ),
        ("no device", RunRequest::default(), Code::ConfigInvalid),
    ];
    for (name, request, code) in cases {
        // Given a project
        let vars = r#"assertVisible: { selector: { text: "${vars.API_HOST}" } }"#;
        let (engine, platform, project) = set_up(Setup {
            extra_flows: BTreeMap::from([(
                "e/vars.flow.yaml".to_owned(),
                flow("e.vars", vars, None),
            )]),
            ..Setup::default()
        })
        .await;

        // When the run is asked for
        let error = engine.start_run(&project, request).await.unwrap_err();

        // Then it's refused before anything is built or written
        assert_eq!(error.code, code, "{name}: {error}");
        assert!(platform.builds.received().is_empty(), "{name}");
        assert!(platform.log().is_empty(), "{name}");
        assert!(
            !engine.configuration().store.join("projects").exists(),
            "{name}"
        );
    }
}

// Events

#[tokio::test]
async fn followers_get_every_entry_once_in_order() {
    // Given two followers that join while the build waits, one from the second entry
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    let from_start = engine.events(&handle.session, 1).await;
    let from_second = engine.events(&handle.session, 2).await;

    // When the run goes on to its end
    platform.builds.release();
    let (first, second) = tokio::join!(collect(from_start), collect(from_second));

    // Then each got the log from where it asked
    let logged = EventLog::<SessionEvent>::entries(&handle.folder.events(), 1).unwrap();
    assert_eq!(first, logged);
    assert_eq!(second, logged[1..]);
    assert_eq!(end_of(&first), (SessionState::Completed, None));
}

// Ended sessions (#121)

#[tokio::test]
async fn an_ended_session_is_let_go_with_its_secrets() {
    // Given a session held running by its build
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        staging: Some("SECRET_PIN=4321\n"),
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, staging_run()).await.unwrap();
    let Some(StartedSession::Running(session)) = engine.started_session(&handle.session) else {
        panic!("The session isn't running");
    };
    assert!(session.upgrade().is_some());

    // When it ends
    platform.builds.release();
    collect(engine.events(&handle.session, 1).await).await;

    // Then the engine keeps its folder and drops the session
    let Some(StartedSession::Ended(folder)) = engine.started_session(&handle.session) else {
        panic!("The session isn't ended");
    };
    assert_eq!(folder, handle.folder.path);
    // Its stream ends once the engine has let go; the session's own task lets go just after.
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
    // Given a build that failed, which leaves no run in the index to replay from
    let failure = CrampetError::new(Code::BuildFailed, "App didn't build");
    let (engine, _, project) = set_up(Setup {
        build_failure: Some(failure.clone()),
        ..Setup::default()
    })
    .await;
    let (handle, live) = run_to_end(&engine, &project, on_sim_1()).await;
    assert!(!engine.is_running_any());

    // When its events are asked for again
    let replayed = collect(engine.events(&handle.session, 1).await).await;
    let from_third = collect(engine.events(&handle.session, 3).await).await;

    // Then they're the log's, from where asked
    assert_eq!(replayed, live);
    assert_eq!(from_third, live[2..]);
    assert_eq!(
        replayed,
        EventLog::<SessionEvent>::entries(&handle.folder.events(), 1).unwrap()
    );
    assert_eq!(end_of(&replayed), (SessionState::Error, Some(failure)));
    // Only the engine knows its folder.
    engine.evidence(&handle.session).await.unwrap();
}

// Cancelling

#[tokio::test]
async fn cancelling_mid_step_stops_the_driver_and_ends_the_run_cancelled() {
    // Given a run stuck in its step
    let (engine, platform, project) = set_up(Setup {
        ui: Some(ui_driver(&Arc::new(HangingDriver))),
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, only("b.next")).await.unwrap();

    // When it's cancelled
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

    // Then the flow never finishes and the driver stops
    assert_eq!(end_of(&entries), (SessionState::Cancelled, None));
    assert!(
        !summaries(&entries)
            .iter()
            .any(|s| s.starts_with("finished"))
    );
    assert!(platform.log().contains(&"stopDriver".to_owned()));

    // Then the index has a cancelled run with no results
    let runs = SqliteRunRepository::new(engine.index().unwrap());
    let run = runs.run(&handle.run).await.unwrap().expect("the run");
    assert_eq!(run.status, RunStatus::Cancelled);
    assert_eq!(run.finished_at, entries.last().map(|e| e.at));
    assert_eq!(runs.results(&handle.run).await.unwrap(), Vec::new());
}

#[tokio::test]
async fn cancelling_an_ended_session_changes_nothing() {
    // Given an ended run
    let (engine, _, project) = set_up(Setup::default()).await;
    let (handle, entries) = run_to_end(&engine, &project, only("b.next")).await;

    // When it's cancelled
    engine.cancel(&handle.session).await;

    // Then its log is as it was
    let after = collect(engine.events(&handle.session, 1).await).await;
    assert_eq!(after, entries);
}

// Preparing the device: the driver starts while the app builds and installs

#[tokio::test]
async fn the_device_boots_and_the_driver_starts_while_the_app_builds() {
    // Given a run whose build waits
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();

    // When the driver has started and only then the build ends
    until_logged(&platform, "startDriver sim-1").await;
    assert!(!platform.log().iter().any(|c| c.starts_with("install")));
    platform.builds.release();
    let entries = collect(engine.events(&handle.session, 1).await).await;

    // Then the states still read building, then preparing
    let mut states = summaries(&entries);
    states.retain(|s| s.starts_with("state"));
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

    // Then the driver waited for its build and the boot, and stops last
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
    assert!(position("startDriver sim-1") < position("install App.app"));
    assert_eq!(log[4], "stopDriver");
}

#[tokio::test]
async fn a_failed_build_or_install_stops_a_driver_that_is_up_or_starting() {
    for (name, fails_build, holds_start) in [
        ("build, driver up", true, false),
        ("build, driver starting", true, true),
        ("install, driver up", false, false),
        ("install, driver starting", false, true),
    ] {
        // Given a build or an install that fails
        let code = if fails_build {
            Code::BuildFailed
        } else {
            Code::ProcessFailed
        };
        let failure = CrampetError::new(code, "broken");
        let (engine, platform, project) = set_up(Setup {
            build_failure: fails_build.then(|| failure.clone()),
            gated: fails_build,
            ..Setup::default()
        })
        .await;
        if !fails_build {
            platform.device.fail_install(failure.clone());
        }
        if holds_start {
            platform.drivers.hold_start();
        }

        // When the run reaches it
        let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
        if fails_build {
            until_logged(&platform, "startDriver sim-1").await;
            platform.builds.release();
        }
        let entries = collect(engine.events(&handle.session, 1).await).await;

        // Then the run fails with it and no driver is left
        let end = (SessionState::Error, Some(failure));
        assert_eq!(end_of(&entries), end, "{name}");
        assert_nothing_left_running(&platform.log());
        let installed = platform.log().iter().any(|c| c.starts_with("install"));
        assert!(!installed, "{name}");
    }
}

#[tokio::test]
async fn a_failed_build_or_install_is_the_error_even_when_the_driver_failed_first() {
    for (name, fails_build) in [("build", true), ("install", false)] {
        // Given a driver that fails to start, and a build or install that fails later
        let code = if fails_build {
            Code::BuildFailed
        } else {
            Code::ProcessFailed
        };
        let failure = CrampetError::new(code, "broken");
        let (engine, platform, project) = set_up(Setup {
            build_failure: fails_build.then(|| failure.clone()),
            gated: fails_build,
            ..Setup::default()
        })
        .await;
        if !fails_build {
            platform.device.hold_install();
            platform.device.fail_install(failure.clone());
        }
        platform
            .drivers
            .fail_start(CrampetError::new(Code::DriverStartFailed, "no driver"));
        let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
        until_logged(&platform, "startDriver sim-1").await;

        // When the build or install then fails
        if fails_build {
            platform.builds.release();
        } else {
            tokio::time::sleep(Duration::from_millis(20)).await;
            platform.device.release_install();
        }
        let entries = collect(engine.events(&handle.session, 1).await).await;

        // Then it's the run's error
        let end = (SessionState::Error, Some(failure));
        assert_eq!(end_of(&entries), end, "{name}");
    }
}

#[tokio::test]
async fn a_driver_that_fails_to_start_ends_the_run() {
    // Given a driver that fails to start
    let failure = CrampetError::new(Code::DriverStartFailed, "no driver");
    let (engine, platform, project) = set_up(Setup::default()).await;
    platform.drivers.fail_start(failure.clone());

    // When a run starts
    let (_, entries) = run_to_end(&engine, &project, on_sim_1()).await;

    // Then it ends with the driver's error
    assert_eq!(end_of(&entries), (SessionState::Error, Some(failure)));
}

/// The build never ends: a run on a device another session has doesn't wait for it (#371).
#[tokio::test]
async fn a_device_in_use_fails_the_run_without_waiting_for_the_build() {
    // Given a device that's taken and a build that never ends
    let failure = CrampetError::new(Code::DeviceUnavailable, "iPhone 17 is in use");
    let (engine, platform, project) = set_up(Setup {
        gated: true,
        ..Setup::default()
    })
    .await;
    platform.device.fail_boot(failure.clone());

    // When a run starts
    let (_, entries) = run_to_end(&engine, &project, on_sim_1()).await;

    // Then it fails at once, without a driver or an install
    assert_eq!(end_of(&entries), (SessionState::Error, Some(failure)));
    let used = |c: &String| c.starts_with("startDriver") || c.starts_with("install");
    assert!(!platform.log().iter().any(used), "{:?}", platform.log());
}

#[tokio::test]
async fn cancelling_during_the_build_stops_a_driver_that_is_up_or_starting() {
    for (name, holds_start) in [("up", false), ("starting", true)] {
        // Given a run that's building, its driver up or still starting
        let (engine, platform, project) = set_up(Setup {
            gated: true,
            ..Setup::default()
        })
        .await;
        if holds_start {
            platform.drivers.hold_start();
        }
        let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
        until_logged(&platform, "startDriver sim-1").await;
        if !holds_start {
            // Up: the fake's start returns at once.
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        // When it's cancelled
        engine.cancel(&handle.session).await;
        let entries = collect(engine.events(&handle.session, 1).await).await;

        // Then no driver is left
        assert_eq!(end_of(&entries).0, SessionState::Cancelled, "{name}");
        let stopped = platform.log().contains(&"stopDriver".to_owned());
        assert_eq!(stopped, !holds_start, "{name}");
        assert_nothing_left_running(&platform.log());
    }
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
        // Given flows that clear the app's data, or keep it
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
            flows: ids(flows),
            ..on_sim_1()
        };

        // When they run
        let (_, entries) = run_to_end(&engine, &project, request).await;

        // Then the app is installed only as often as the data has to go
        let mut passed = summaries(&entries);
        passed.retain(|line| line.ends_with("clean passed"));
        let clean_flows = flows.iter().filter(|id| id.ends_with("clean")).count();
        assert_eq!(passed.len(), clean_flows, "{flows:?}");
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
async fn a_driver_that_exits_or_stops_answering_costs_one_flow_and_is_started_again() {
    for stops in [Stops::Exiting, Stops::NotAnswering] {
        // Given a first driver that stops in use
        let (engine, platform, project, request) = set_up_titles(3).await;
        platform.drivers.stop_in_use(stops, 1);

        // When three flows run
        let (_, entries) = run_to_end(&engine, &project, request).await;

        // Then one flow errors and a new driver runs the rest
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
            ],
            "{stops:?}"
        );
        assert_eq!(
            driver_calls(&platform),
            [STARTED, "stopDriver", STARTED, "stopDriver"],
            "{stops:?}"
        );
    }
}

#[tokio::test]
async fn a_run_ends_when_its_driver_stops_after_starting_again_three_times() {
    // Given drivers that all stop in use
    let (engine, platform, project, request) = set_up_titles(5).await;
    platform.drivers.stop_in_use(Stops::Exiting, usize::MAX);

    // When five flows run
    let (_, entries) = run_to_end(&engine, &project, request).await;

    // Then the fourth driver's stop ends the run
    assert_eq!(
        summaries(&entries).last().unwrap(),
        "state error DRIVER_UNAVAILABLE"
    );
    let mut finished = story(&entries);
    finished.retain(|line| line.starts_with("finished"));
    assert_eq!(finished.len(), 4, "{finished:?}");
    assert_eq!(driver_calls(&platform), [STARTED, "stopDriver"].repeat(4));
}

#[tokio::test]
async fn a_driver_that_stops_during_the_last_flow_isnt_started_again() {
    // Given a driver that stops in use
    let (engine, platform, project, request) = set_up_titles(1).await;
    platform.drivers.stop_in_use(Stops::Exiting, 1);

    // When the only flow runs
    let (_, entries) = run_to_end(&engine, &project, request).await;

    // Then the run completes without another driver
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
    // Given a driver that stops and can't be started again
    let (engine, platform, project, request) = set_up_titles(2).await;
    platform.drivers.stop_in_use(Stops::Exiting, 1);
    let failure = CrampetError::new(Code::DriverStartFailed, "No driver");
    platform.drivers.on_restart(Restarts::Fail(failure));

    // When the flows run
    let (_, entries) = run_to_end(&engine, &project, request).await;

    // Then the run ends with the start's error
    assert_eq!(
        summaries(&entries).last().unwrap(),
        "state error DRIVER_START_FAILED"
    );
}

#[tokio::test]
async fn a_run_cancelled_while_its_driver_starts_again_leaves_no_driver() {
    // Given a run whose restart never ends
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

    // When it's cancelled
    engine.cancel(&handle.session).await;
    let entries = collect(engine.events(&handle.session, 1).await).await;

    // Then the start is dropped
    assert_eq!(end_of(&entries).0, SessionState::Cancelled);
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
        retries: Some(retries),
        ..only("t.1")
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
async fn a_flow_that_fails_and_then_passes_is_flaky_and_leaves_nothing_to_heal() {
    // Given a flow that passes on its second attempt
    let (engine, project) = set_up_flaky(1, false).await;

    // When it runs with retries
    let (run, entries) = run_to_end(&engine, &project, retrying(3)).await;

    // Then it's flaky and the run passes
    assert_eq!(
        finished(&entries),
        ["finished t.1 failed", "finished t.1 flaky"]
    );
    let progress = progress_of(&entries);
    assert_eq!(progress.outcome(), RunOutcome::Passed);
    assert_eq!(progress.flows.len(), 1);
    assert_eq!(progress.flows[0].attempt, 2);
    let sessions = engine.sessions(&project, 1).await.unwrap();
    let statuses: Vec<_> = sessions[0].flows.iter().map(|f| f.status).collect();
    assert_eq!(statuses, [RunResultStatus::Flaky]);

    // Then each attempt keeps its evidence, and there's nothing to heal
    let artifacts = summaries(&entries);
    assert!(artifacts.contains(&"artifact t.1/divergence.snapshot.json".to_owned()));
    assert!(artifacts.contains(&"artifact t.1@2/001-s1.snapshot.json".to_owned()));
    let requests = engine.heal_requests(&project, &run.run).await.unwrap();
    assert!(requests.is_empty(), "{requests:?}");
}

#[tokio::test]
async fn a_flow_still_failing_after_its_last_retry_is_failed() {
    // Given a flow that never passes
    let (engine, project) = set_up_flaky(usize::MAX, false).await;

    // When it runs with two retries
    let (_, entries) = run_to_end(&engine, &project, retrying(2)).await;

    // Then it fails once, with the last attempt's evidence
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
    // Given a flow that passes on its third attempt: the second run's retry
    let (engine, project) = set_up_flaky(2, false).await;
    let request = RunRequest {
        retries: None,
        ..retrying(0)
    };

    // When it runs with no retries asked for
    let (_, once) = run_to_end(&engine, &project, request.clone()).await;

    // Then it runs once
    assert_eq!(finished(&once), ["finished t.1 failed"]);

    // When `crampet.yaml` asks for one
    let file = project.root.join(".crampet/crampet.yaml");
    let mut yaml = fs::read_to_string(&file).unwrap();
    yaml.push_str("defaults: { retries: 1 }\n");
    fs::write(&file, yaml).unwrap();
    let project = engine.open_project(&project.root).await.unwrap();
    let (_, retried) = run_to_end(&engine, &project, request).await;

    // Then it's retried
    assert_eq!(
        finished(&retried),
        ["finished t.1 failed", "finished t.1 flaky"]
    );
}

#[tokio::test]
async fn a_run_cancelled_during_a_retry_keeps_the_first_failure() {
    // Given a retry that never gets a screen
    let (engine, project) = set_up_flaky(usize::MAX, true).await;
    let handle = engine.start_run(&project, retrying(1)).await.unwrap();

    // When the run is cancelled as its second attempt starts a step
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

    // Then the first attempt's failure is the flow's verdict
    let progress = progress_of(&entries);
    assert_eq!(progress.outcome(), RunOutcome::Cancelled);
    assert!(matches!(
        &progress.verdicts()[..],
        [Verdict::Finished(flow, result)]
            if flow.attempt == 1 && result.status == RunResultStatus::Failed
    ));
}
