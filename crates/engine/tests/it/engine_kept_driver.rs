//! Runs that leave their driver for the next one (ADR-0019), on a fake platform.

use crate::support;

use std::fs;
use std::sync::Arc;

use crampet_device_test_support::ui_driver;
use crampet_engine::session_event::{SessionEvent, SessionState};
use crampet_engine::{DeviceRequest, Engine, KeepsDriver, RunHandle, RunRequest};
use crampet_projects::Project;
use support::runs::{HangingDriver, Setup, end_of, only, run_to_end, set_up};
use support::{FakePlatform, collect, sim_1};

/// Runs `b.next`, which fails on the fake's first screen: a failed flow's driver is kept too.
fn keeping() -> RunRequest {
    RunRequest {
        keeps_driver: KeepsDriver::InProcess,
        ..only("b.next")
    }
}

async fn run(engine: &Engine, project: &Project, request: RunRequest) -> (RunHandle, SessionState) {
    let (handle, entries) = run_to_end(engine, project, request).await;
    (handle, end_of(&entries).0)
}

/// What happened to drivers, in order.
fn drivers(platform: &FakePlatform) -> Vec<String> {
    let mut log = platform.log();
    log.retain(|call| {
        call.ends_with("Driver") && call != "buildDriver" || call.starts_with("startDriver")
    });
    log
}

#[tokio::test]
async fn the_next_runs_use_the_driver_with_their_own_logs_until_shutdown() {
    // Given runs that keep their driver, which logs the secret it types
    let (engine, platform, project) = set_up(Setup {
        typed: Some("4321"),
        staging: Some("SECRET_PIN=4321\n"),
        ..Setup::default()
    })
    .await;
    let request = RunRequest {
        environment: Some("staging".to_owned()),
        ..keeping()
    };

    // When three run and the engine shuts down
    let mut handles = Vec::new();
    for _ in 0..3 {
        let (handle, state) = run(&engine, &project, request.clone()).await;
        assert_eq!(state, SessionState::Completed);
        handles.push(handle);
    }
    engine.shutdown().await;

    // Then one driver served them all
    assert_eq!(
        drivers(&platform),
        [
            "startDriver sim-1",
            "restDriver",
            "reuseDriver",
            "restDriver",
            "reuseDriver",
            "restDriver",
            "stopDriver"
        ]
    );

    // Then each run has its own driver log, without the secret
    for handle in handles {
        let log = fs::read_to_string(handle.folder.artifacts().join("driver.log")).unwrap();
        assert_eq!(log, "Type '${secrets.PIN}' into Application\n");
    }
}

#[tokio::test]
async fn a_driver_that_stopped_answering_is_replaced() {
    // Given a kept driver that got stuck
    let (engine, platform, project) = set_up(Setup::default()).await;
    run(&engine, &project, keeping()).await;
    platform.drivers.get_stuck();

    // When the next run starts
    let (_, state) = run(&engine, &project, keeping()).await;

    // Then it runs on a new one
    assert_eq!(state, SessionState::Completed);
    assert_eq!(
        drivers(&platform),
        [
            "startDriver sim-1",
            "restDriver",
            "stopDriver",
            "startDriver sim-1",
            "restDriver"
        ]
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn a_plain_run_and_a_device_session_start_their_own_driver() {
    for (name, is_device_session) in [("a plain run", false), ("a device session", true)] {
        // Given a kept driver
        let (engine, platform, project) = set_up(Setup::default()).await;
        run(&engine, &project, keeping()).await;

        // When something that keeps nothing uses the device
        if is_device_session {
            let request = DeviceRequest {
                device: Some(sim_1()),
                ..DeviceRequest::default()
            };
            // Whether the fake app opens doesn't matter here.
            if let Ok(bench) = engine.open_device(&project, request).await {
                bench.stop().await;
            }
        } else {
            let request = RunRequest {
                keeps_driver: KeepsDriver::No,
                ..keeping()
            };
            run(&engine, &project, request).await;
        }

        // Then the kept one is stopped and its own is too at the end
        assert_eq!(
            drivers(&platform),
            [
                "startDriver sim-1",
                "restDriver",
                "stopDriver",
                "startDriver sim-1",
                "stopDriver"
            ],
            "{name}"
        );
    }
}

#[tokio::test]
async fn turning_the_machines_setting_off_stops_the_kept_driver() {
    // Given a kept driver, with the setting on as it starts
    let (engine, platform, project) = set_up(Setup::default()).await;
    assert!(engine.keeps_simulator_ready().unwrap());
    run(&engine, &project, keeping()).await;
    engine.release_simulators(&project.root.join("another"));
    assert_eq!(drivers(&platform), ["startDriver sim-1", "restDriver"]);

    // When it's turned off
    engine.set_keeps_simulator_ready(false).unwrap();
    engine.shutdown().await;

    // Then the driver stops, and the setting is remembered
    assert_eq!(
        drivers(&platform),
        ["startDriver sim-1", "restDriver", "stopDriver"]
    );
    assert!(!engine.keeps_simulator_ready().unwrap());
    engine.set_keeps_simulator_ready(true).unwrap();
    assert!(engine.keeps_simulator_ready().unwrap());
}

/// The window closes, or the setting goes off, while its run is under way.
#[tokio::test]
async fn a_project_let_go_during_its_run_leaves_no_driver() {
    // Given a run under way
    let (engine, platform, project) = set_up(Setup::default()).await;
    let handle = engine.start_run(&project, keeping()).await.unwrap();

    // When its project is let go
    engine.release_simulators(&project.root);
    collect(engine.events(&handle.session, 1).await).await;

    // Then the driver stops with the run
    assert_eq!(drivers(&platform), ["startDriver sim-1", "stopDriver"]);
}

#[tokio::test]
async fn a_cancelled_run_stops_its_driver() {
    // Given a run stuck in its step
    let (engine, platform, project) = set_up(Setup {
        ui: Some(ui_driver(&Arc::new(HangingDriver))),
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, keeping()).await.unwrap();

    // When it's cancelled
    let mut stream = engine.events(&handle.session, 1).await;
    while let Some(entry) = stream.next().await {
        if matches!(entry.unwrap().event, SessionEvent::RunStepStarted { .. }) {
            engine.cancel(&handle.session).await;
        }
    }

    // Then its driver isn't kept
    assert_eq!(drivers(&platform), ["startDriver sim-1", "stopDriver"]);
}

#[tokio::test]
async fn a_run_that_never_got_to_its_flows_gives_the_driver_back() {
    // Given a kept driver and a build that will fail once
    let (engine, platform, project) = set_up(Setup::default()).await;
    run(&engine, &project, keeping()).await;
    platform.builds.fail_next();

    // When that run fails and another follows
    let (_, failed) = run(&engine, &project, keeping()).await;
    run(&engine, &project, keeping()).await;

    // Then the same driver is still there
    assert_eq!(failed, SessionState::Error);
    let log = drivers(&platform);
    let started = log.iter().filter(|call| call.starts_with("startDriver"));
    assert_eq!(started.count(), 1, "{log:?}");
    assert!(!log.contains(&"stopDriver".to_owned()), "{log:?}");
    engine.shutdown().await;
    assert_eq!(drivers(&platform).last().unwrap(), "stopDriver");
}
