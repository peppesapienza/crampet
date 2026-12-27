//! Reruns on one real driver (ADR-0019): how long they take, that they all pass, and that no run's
//! secret is in any driver log. It works on a copy of the fixture.
//!
//!     CRAMPET_E2E=1 [CRAMPET_E2E_DEVICE_ID=<udid>] [CRAMPET_E2E_RERUNS=<n>] cargo nextest run \
//!         -p crampet-engine --test engine_kept_driver_e2e --run-ignored all --no-capture
#![cfg(target_os = "macos")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crampet_device::DeviceId;
use crampet_engine::session_event::{SessionEvent, SessionState};
use crampet_engine::{Engine, EngineConfiguration, KeepsDriver, RunRequest};
use crampet_execution::RunResultStatus;
use crampet_primitives::FlowId;
use crampet_projects::Project;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Runs `flows` (all of them when empty) and returns the driver's log and how long it took.
async fn run(engine: &Engine, project: &Project, flows: &[&str]) -> (String, Duration) {
    let started = Instant::now();
    let request = RunRequest {
        flows: flows.iter().map(|id| FlowId::new(*id)).collect(),
        environment: Some("local".to_owned()),
        device: std::env::var("CRAMPET_E2E_DEVICE_ID")
            .ok()
            .map(DeviceId::new),
        keeps_driver: KeepsDriver::InProcess,
        ..RunRequest::default()
    };
    let handle = engine.start_run(project, request).await.unwrap();
    let mut events = engine.events(&handle.session, 1).await;
    let mut ended = None;
    while let Some(entry) = events.next().await {
        match entry.unwrap().event {
            SessionEvent::RunFlowFinished { result } => {
                assert_eq!(result.status, RunResultStatus::Passed, "{result:?}");
            }
            SessionEvent::StateChanged { state, error } => ended = Some((state, error)),
            _ => {}
        }
    }
    let elapsed = started.elapsed();
    assert_eq!(ended, Some((SessionState::Completed, None)));
    let log = std::fs::read_to_string(handle.folder.artifacts().join("driver.log")).unwrap();
    (log, elapsed)
}

fn median(mut times: Vec<Duration>) -> Duration {
    times.sort_unstable();
    times[times.len() / 2]
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn reruns_share_a_driver_and_hide_each_others_secrets() {
    if std::env::var("CRAMPET_E2E").as_deref() != Ok("1") {
        return;
    }
    let reruns: usize = std::env::var("CRAMPET_E2E_RERUNS")
        .ok()
        .map_or(3, |n| n.parse().unwrap());
    let root = std::env::temp_dir().join(format!("crampet-kept-e2e-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    for item in ["SampleApp", "SampleApp.xcodeproj", ".crampet"] {
        let from = repo().join("fixtures/sample-ios-app").join(item);
        let copied = Command::new("cp")
            .arg("-R")
            .arg(from)
            .arg(root.join(item))
            .status();
        assert!(copied.unwrap().success(), "copying {item}");
    }
    std::fs::copy(
        repo().join("scripts/bench/ports/crampet/one-step.flow.yaml"),
        root.join(".crampet/flows/one-step.flow.yaml"),
    )
    .unwrap();
    let password = |password: &str| {
        let values =
            format!("TEST_USER_EMAIL=qa@example.com\nSECRET_TEST_USER_PASSWORD={password}\n");
        std::fs::write(root.join(".crampet/env/local.env"), values).unwrap();
    };
    password("first-password-of-two");
    // Without the caller's variables, which win over the file.
    let environment: BTreeMap<String, String> = std::env::vars()
        .filter(|(name, _)| !name.contains("TEST_USER"))
        .collect();
    let engine = Engine::new(EngineConfiguration::new(
        repo().join(".build/e2e-rust"),
        environment,
    ));
    let project = engine.open_project(&root).await.unwrap();

    let (_, first) = run(&engine, &project, &["bench.one-step"]).await;
    println!("one step, a new driver: {first:?}");
    let mut one_step = Vec::new();
    for _ in 0..reruns {
        one_step.push(run(&engine, &project, &["bench.one-step"]).await.1);
    }
    println!("one step, reruns: {one_step:?}");
    println!("one step, reruns' median: {:?}", median(one_step.clone()));

    let mut logs = vec![run(&engine, &project, &["auth.sign-in"]).await.0];
    password("second-password-of-two");
    logs.push(run(&engine, &project, &["auth.sign-in"]).await.0);
    for log in &logs {
        assert!(log.contains("${secrets.TEST_USER_PASSWORD}"), "{log}");
        assert!(!log.contains("password-of"), "{log}");
        assert!(!log.contains("-password"), "{log}");
    }

    let mut every_flow = Vec::new();
    for _ in 0..reruns {
        every_flow.push(run(&engine, &project, &[]).await.1);
    }
    println!("every flow, reruns: {every_flow:?}");
    engine.shutdown().await;

    let driver_left = Command::new("pgrep")
        .args(["-f", "CrampetDriverUITests/testServe"])
        .output()
        .unwrap();
    println!(
        "drivers left on this Mac: {:?}",
        String::from_utf8_lossy(&driver_left.stdout)
    );
    assert!(
        median(one_step) + Duration::from_secs(2) < first,
        "a rerun saves the driver's start and stop"
    );
    let _ = std::fs::remove_dir_all(root);
}
