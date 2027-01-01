//! Selector drift on a real simulator: the fixture's renamed ids pass through a fallback, the
//! proposal is accepted on a copy of the fixture, and the next run has no warning.
//!
//!     CRAMPET_E2E=1 [CRAMPET_E2E_DEVICE_ID=<udid>] cargo nextest run \
//!         -p crampet-engine --test engine_promotion_e2e --run-ignored all --no-capture
#![cfg(target_os = "macos")]

use std::path::{Path, PathBuf};
use std::process::Command;

use crampet_device::DeviceId;
use crampet_engine::session_event::{SessionEvent, SessionState};
use crampet_engine::{Engine, EngineConfiguration, RunRequest};
use crampet_execution::{RunResultStatus, StepWarning};
use crampet_primitives::{FlowId, RunId};
use crampet_projects::Project;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Runs `auth.sign-in`, which must pass, and returns the run and its steps' warnings.
async fn run(engine: &Engine, project: &Project) -> (RunId, Vec<StepWarning>) {
    let request = RunRequest {
        flows: vec![FlowId::new("auth.sign-in")],
        environment: Some("local".to_owned()),
        device: std::env::var("CRAMPET_E2E_DEVICE_ID")
            .ok()
            .map(DeviceId::new),
        ..RunRequest::default()
    };
    let handle = engine.start_run(project, request).await.unwrap();
    let mut events = engine.events(&handle.session, 1).await;
    let mut warnings = Vec::new();
    let mut ended = None;
    while let Some(entry) = events.next().await {
        match entry.unwrap().event {
            SessionEvent::RunStepResult { step } => warnings.extend(step.warnings),
            SessionEvent::RunFlowFinished { result } => {
                assert_eq!(result.status, RunResultStatus::Passed, "{result:?}");
            }
            SessionEvent::StateChanged { state, error } => ended = Some((state, error)),
            _ => {}
        }
    }
    assert_eq!(ended, Some((SessionState::Completed, None)));
    (handle.run, warnings)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn a_renamed_id_is_promoted_from_the_fallback_that_passed() {
    if std::env::var("CRAMPET_E2E").as_deref() != Ok("1") {
        return;
    }
    let root = std::env::temp_dir().join(format!("crampet-drift-e2e-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    for item in ["SampleApp", "SampleApp.xcodeproj", ".crampet"] {
        let copied = Command::new("cp")
            .arg("-R")
            .arg(repo().join("fixtures/sample-ios-app").join(item))
            .arg(root.join(item))
            .status();
        assert!(copied.unwrap().success(), "copying {item}");
    }
    let flow = root.join(".crampet/flows/auth/sign-in.flow.yaml");
    let renamed = std::fs::read_to_string(&flow).unwrap().replace(
        "\"-crampetDisableAnimations\"",
        "\"-crampetDisableAnimations\", \"-crampetVariant\", \"drift-renamed-ids\"",
    );
    std::fs::write(&flow, renamed).unwrap();
    let engine = Engine::new(EngineConfiguration::new(
        repo().join(".build/e2e-rust"),
        std::env::vars().collect(),
    ));
    let project = engine.open_project(&root).await.unwrap();

    let (first, warnings) = run(&engine, &project).await;
    assert_eq!(warnings, [StepWarning::SelectorDrift { fallback: 0 }]);
    let proposals = engine.promote_fallbacks(&project, &first).await.unwrap();
    let [proposal] = proposals[..] else {
        panic!("one proposal: {proposals:?}")
    };
    engine.accept_heal(&project, &proposal).await.unwrap();

    let accepted = std::fs::read_to_string(&flow).unwrap();
    println!("{accepted}");
    let (second, warnings) = run(&engine, &project).await;
    assert_eq!(warnings, []);
    assert_eq!(
        engine.promote_fallbacks(&project, &second).await.unwrap(),
        []
    );
    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(root);
}
