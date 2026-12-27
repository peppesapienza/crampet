//! Runs that leave their driver for the next one (ADR-0019), on a fake platform.

mod support;

use std::fs;
use std::sync::Arc;

use crampet_device_test_support::ui_driver;
use crampet_engine::session_event::{SessionEvent, SessionState};
use crampet_engine::{DeviceRequest, Engine, KeepsDriver, RunHandle, RunRequest};
use crampet_primitives::FlowId;
use crampet_projects::Project;
use support::runs::{HangingDriver, Setup, on_sim_1, set_up};
use support::{FakePlatform, collect, sim_1};

/// Runs `b.next`, which fails on the fake's first screen: a failed flow's driver is kept too.
fn keeping() -> RunRequest {
    RunRequest {
        flows: vec![FlowId::new("b.next")],
        keeps_driver: KeepsDriver::InProcess,
        ..on_sim_1()
    }
}

async fn run(engine: &Engine, project: &Project, request: RunRequest) -> (RunHandle, SessionState) {
    let handle = engine.start_run(project, request).await.unwrap();
    let entries = collect(engine.events(&handle.session, 1).await).await;
    let SessionEvent::StateChanged { state, .. } = entries.last().unwrap().event else {
        panic!("a session ends with a state")
    };
    (handle, state)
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
async fn the_next_run_uses_the_driver_and_shutdown_stops_it() {
    let (engine, platform, project) = set_up(Setup::default()).await;

    for _ in 0..3 {
        assert_eq!(
            run(&engine, &project, keeping()).await.1,
            SessionState::Completed
        );
    }
    engine.shutdown().await;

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
}

#[tokio::test]
async fn each_run_gets_its_own_driver_log() {
    let (engine, _platform, project) = set_up(Setup {
        typed: Some("4321"),
        staging: Some("SECRET_PIN=4321\n"),
        ..Setup::default()
    })
    .await;
    let request = RunRequest {
        environment: Some("staging".to_owned()),
        ..keeping()
    };

    let (first, _) = run(&engine, &project, request.clone()).await;
    let (second, _) = run(&engine, &project, request).await;

    for handle in [first, second] {
        let log = fs::read_to_string(handle.folder.artifacts().join("driver.log")).unwrap();
        assert_eq!(log, "Type '${secrets.PIN}' into Application\n");
    }
    engine.shutdown().await;
}

#[tokio::test]
async fn a_driver_that_stopped_answering_is_replaced() {
    let (engine, platform, project) = set_up(Setup::default()).await;
    run(&engine, &project, keeping()).await;

    platform.drivers.get_stuck();
    let (_, state) = run(&engine, &project, keeping()).await;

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
async fn a_plain_run_and_a_device_session_start_their_own() {
    let (engine, platform, project) = set_up(Setup::default()).await;
    run(&engine, &project, keeping()).await;
    run(
        &engine,
        &project,
        RunRequest {
            keeps_driver: KeepsDriver::No,
            ..keeping()
        },
    )
    .await;
    let started_fresh = [
        "startDriver sim-1",
        "restDriver",
        "stopDriver",
        "startDriver sim-1",
        "stopDriver",
    ];
    assert_eq!(drivers(&platform), started_fresh);

    run(&engine, &project, keeping()).await;
    let request = DeviceRequest {
        device: Some(sim_1()),
        ..DeviceRequest::default()
    };
    // Whether the fake app opens doesn't matter here.
    if let Ok(bench) = engine.open_device(&project, request).await {
        bench.stop().await;
    }
    assert_eq!(drivers(&platform)[5..], started_fresh);
}

#[tokio::test]
async fn the_machine_s_setting_stops_the_driver_when_turned_off() {
    let (engine, platform, project) = set_up(Setup::default()).await;
    assert!(engine.keeps_simulator_ready().unwrap(), "on at first");
    run(&engine, &project, keeping()).await;

    engine.release_simulators(&project.root.join("another"));
    assert_eq!(drivers(&platform), ["startDriver sim-1", "restDriver"]);
    engine.set_keeps_simulator_ready(false).unwrap();
    engine.shutdown().await;

    assert!(!engine.keeps_simulator_ready().unwrap());
    engine.set_keeps_simulator_ready(true).unwrap();
    assert!(engine.keeps_simulator_ready().unwrap());
    assert_eq!(
        drivers(&platform),
        ["startDriver sim-1", "restDriver", "stopDriver"]
    );
}

/// The window closes, or the setting goes off, while its run is under way.
#[tokio::test]
async fn a_project_let_go_during_its_run_leaves_no_driver() {
    let (engine, platform, project) = set_up(Setup::default()).await;

    let handle = engine.start_run(&project, keeping()).await.unwrap();
    engine.release_simulators(&project.root);
    collect(engine.events(&handle.session, 1).await).await;

    assert_eq!(drivers(&platform), ["startDriver sim-1", "stopDriver"]);
}

#[tokio::test]
async fn a_cancelled_run_stops_its_driver() {
    let (engine, platform, project) = set_up(Setup {
        ui: Some(ui_driver(&Arc::new(HangingDriver))),
        ..Setup::default()
    })
    .await;

    let handle = engine.start_run(&project, keeping()).await.unwrap();
    let mut stream = engine.events(&handle.session, 1).await;
    while let Some(entry) = stream.next().await {
        if matches!(entry.unwrap().event, SessionEvent::RunStepStarted { .. }) {
            engine.cancel(&handle.session).await;
        }
    }

    assert_eq!(drivers(&platform), ["startDriver sim-1", "stopDriver"]);
}

#[tokio::test]
async fn a_run_that_never_got_to_its_flows_gives_the_driver_back() {
    let (engine, platform, project) = set_up(Setup::default()).await;
    run(&engine, &project, keeping()).await;

    platform.builds.fail_next();
    assert_eq!(
        run(&engine, &project, keeping()).await.1,
        SessionState::Error
    );
    run(&engine, &project, keeping()).await;

    let log = drivers(&platform);
    let started = log.iter().filter(|call| call.starts_with("startDriver"));
    assert_eq!(started.count(), 1, "{log:?}");
    assert!(!log.contains(&"stopDriver".to_owned()), "{log:?}");
    engine.shutdown().await;
    assert_eq!(drivers(&platform).last().unwrap(), "stopDriver");
}
