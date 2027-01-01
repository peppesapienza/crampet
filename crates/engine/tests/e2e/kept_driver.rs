//! Reruns on one real driver (ADR-0019): they save its start, and no run's secret is in any
//! driver log. It works on a copy of the fixture.
//!
//!     CRAMPET_E2E=1 [CRAMPET_E2E_DEVICE_ID=<udid>] cargo nextest run -p crampet-engine \
//!         --test e2e kept_driver:: --run-ignored all --no-capture
//!
//! `CRAMPET_E2E_RERUNS=<n>` also times `n` reruns of one step and of every flow, for a benchmark.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use crampet_device::DeviceId;
use crampet_engine::session_event::{SessionEvent, SessionState};
use crampet_engine::{Engine, EngineConfiguration, KeepsDriver, RunRequest};
use crampet_execution::RunResultStatus;
use crampet_primitives::FlowId;
use crampet_projects::Project;

use crate::fixture::{self, repo};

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

/// The project's `local` environment, with this password.
fn set_password(root: &Path, password: &str) {
    let values = format!("TEST_USER_EMAIL=qa@example.com\nSECRET_TEST_USER_PASSWORD={password}\n");
    std::fs::write(root.join(".crampet/env/local.env"), values).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn reruns_share_a_driver_and_hide_each_others_secrets() {
    if std::env::var("CRAMPET_E2E").as_deref() != Ok("1") {
        return;
    }
    // Given the fixture with a one-step flow, without the caller's variables, which win over the
    // environment's file
    let root = fixture::project();
    std::fs::create_dir_all(root.join(".crampet/env")).unwrap();
    std::fs::copy(
        repo().join("scripts/bench/ports/crampet/one-step.flow.yaml"),
        root.join(".crampet/flows/one-step.flow.yaml"),
    )
    .unwrap();
    set_password(&root, "first-password-of-two");
    let environment: BTreeMap<String, String> = std::env::vars()
        .filter(|(name, _)| !name.contains("TEST_USER"))
        .collect();
    let store = repo().join(".build/e2e-rust");
    let engine = Engine::new(EngineConfiguration::new(store, environment));
    let project = engine.open_project(&root).await.unwrap();

    // When a flow is run again
    let (_, first) = run(&engine, &project, &["bench.one-step"]).await;
    let (_, rerun) = run(&engine, &project, &["bench.one-step"]).await;

    // Then it saves the driver's start and stop
    println!("▸ one step: {first:?}, then {rerun:?}");
    assert!(
        rerun + Duration::from_secs(2) < first,
        "{first:?}, {rerun:?}"
    );

    // When two runs type two passwords
    let mut logs = vec![run(&engine, &project, &["auth.sign-in"]).await.0];
    set_password(&root, "second-password-of-two");
    logs.push(run(&engine, &project, &["auth.sign-in"]).await.0);

    // Then neither is in a log of the driver they share
    for log in &logs {
        assert!(log.contains("${secrets.TEST_USER_PASSWORD}"), "{log}");
        assert!(!log.contains("-password"), "{log}");
    }

    benchmark(&engine, &project).await;
    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(root);
}

async fn benchmark(engine: &Engine, project: &Project) {
    let reruns = std::env::var("CRAMPET_E2E_RERUNS").map_or(0, |reruns| reruns.parse().unwrap());
    for (what, flows) in [("one step", &["bench.one-step"][..]), ("every flow", &[])] {
        for _ in 0..reruns {
            println!(
                "▸ {what}, a rerun: {:?}",
                run(engine, project, flows).await.1
            );
        }
    }
}
