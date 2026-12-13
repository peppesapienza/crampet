//! A whole authoring session on the fixture with the real
//! `claude` (the user's own login, a few cents) and a simulator: plan, explore, synthesize,
//! verify, save, then the saved flow runs as `crampet run` would. The human's side answers every
//! prompt as a hurried reviewer would. It works on a copy of the fixture, so the saved flow never
//! lands in the repository.
//!
//!     CRAMPET_E2E=1 cargo nextest run -p crampet-engine --test engine_authoring_e2e --run-ignored all
//!     CRAMPET_E2E=1 CRAMPET_E2E_DEVICE_ID=<udid> cargo nextest run -p crampet-engine …
#![cfg(target_os = "macos")]

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crampet_device::DeviceId;
use crampet_engine::session_event::SessionEvent;
use crampet_engine::session_event::{AuthoringState, FlowRecord, PlanRecord};
use crampet_engine::{AuthoringReply, AuthoringRequest, Engine, EngineConfiguration, RunRequest};

use crampet_execution::RunResultStatus;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator and claude: CRAMPET_E2E=1"]
#[expect(clippy::too_many_lines, reason = "one session, step by step")]
async fn authors_a_flow_that_then_runs() {
    if std::env::var("CRAMPET_E2E").as_deref() != Ok("1") {
        return;
    }
    let device = std::env::var("CRAMPET_E2E_DEVICE_ID")
        .ok()
        .map(DeviceId::new);
    let root = std::env::temp_dir().join(format!(
        "crampet-author-e2e-{}",
        uuid::Uuid::new_v4().to_string().to_uppercase()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let fixture = repo().join("fixtures/sample-ios-app");
    for item in ["SampleApp", "SampleApp.xcodeproj", ".crampet"] {
        let copied = Command::new("cp")
            .arg("-R")
            .arg(fixture.join(item))
            .arg(root.join(item))
            .status()
            .unwrap();
        assert!(copied.success(), "copying {item}");
    }
    let mut environment: BTreeMap<String, String> = std::env::vars().collect();
    environment.insert("TEST_USER_EMAIL".to_owned(), "qa@example.com".to_owned());
    environment.insert(
        "SECRET_TEST_USER_PASSWORD".to_owned(),
        "e2e-password".to_owned(),
    );
    let engine = Engine::new(EngineConfiguration::new(
        repo().join(".build/e2e-rust"),
        environment,
    ));
    let project = engine.open_project(&root).await.unwrap();

    let handle = engine
        .start_authoring(
            &project,
            AuthoringRequest {
                environment: Some("local".to_owned()),
                device: device.clone(),
                launch_arguments: vec![
                    "-crampetSkipLogin".to_owned(),
                    "-crampetDisableAnimations".to_owned(),
                ],
                ..AuthoringRequest::new("Open the account details sheet from Home, then close it")
            },
        )
        .await
        .unwrap();
    let session = handle.session;
    let mut last: Option<SessionEvent> = None;
    let mut plan: Option<PlanRecord> = None;
    let mut events = engine.events(&session, 1).await;
    let followed = tokio::time::timeout(Duration::from_mins(30), async {
        while let Some(entry) = events.next().await {
            let entry = entry.unwrap();
            println!("▸ {} {:?}", entry.seq, entry.event);
            let reply = match &entry.event {
                SessionEvent::PlanProposed { plan: proposed } => {
                    plan = Some(proposed.clone());
                    None
                }
                SessionEvent::AuthoringStateChanged {
                    state: AuthoringState::AwaitingPlanReview,
                    ..
                } => Some(match &plan {
                    Some(plan) if plan.questions.iter().any(|q| q.answer.is_none()) => {
                        let answers: HashMap<String, String> = plan
                            .questions
                            .iter()
                            .map(|q| (q.text.clone(), "Use the defaults".to_owned()))
                            .collect();
                        AuthoringReply::EditPlan(plan.answering(&answers))
                    }
                    _ => AuthoringReply::ApprovePlan,
                }),
                SessionEvent::PlanEdited { plan: edited } => {
                    plan = Some(edited.clone());
                    Some(AuthoringReply::ApprovePlan)
                }
                SessionEvent::AuthoringStateChanged {
                    state: AuthoringState::NeedsInput,
                    ..
                } => Some(AuthoringReply::answer("Go ahead as you think best")),
                SessionEvent::AuthoringStateChanged {
                    state: AuthoringState::AwaitingReview,
                    ..
                } => Some(AuthoringReply::ApproveRecording),
                SessionEvent::AuthoringStateChanged {
                    state: AuthoringState::AwaitingSave,
                    ..
                } => Some(AuthoringReply::Save),
                _ => None,
            };
            last = Some(entry.event);
            if let Some(reply) = reply {
                engine.reply(&session, reply).await.unwrap();
            }
        }
    })
    .await;
    if followed.is_err() {
        engine.cancel(&session).await;
        panic!("The session took more than 30 minutes");
    }
    assert_eq!(
        last,
        Some(SessionEvent::AuthoringStateChanged {
            state: AuthoringState::Done,
            error: None
        })
    );

    let run = engine
        .start_run(
            &project,
            RunRequest {
                flows: vec![handle.flow_id.clone()],
                environment: Some("local".to_owned()),
                device,
                ..RunRequest::default()
            },
        )
        .await
        .unwrap();
    let mut result: Option<FlowRecord> = None;
    let mut events = engine.events(&run.session, 1).await;
    while let Some(entry) = events.next().await {
        if let SessionEvent::RunFlowFinished { result: finished } = entry.unwrap().event {
            result = Some(finished);
        }
    }
    assert_eq!(
        result.as_ref().map(|result| result.status),
        Some(RunResultStatus::Passed),
        "{result:?}"
    );
}
