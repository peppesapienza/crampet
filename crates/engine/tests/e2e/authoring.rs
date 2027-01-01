//! A whole authoring session on the fixture with the real
//! `claude` (the user's own login, a few cents) and a simulator: plan, explore, synthesize,
//! verify, save, then the saved flow runs as `crampet run` would. The human's side answers every
//! prompt as a hurried reviewer would. It works on a copy of the fixture, so the saved flow never
//! lands in the repository.
//!
//!     CRAMPET_E2E=1 cargo nextest run -p crampet-engine --test e2e authoring:: --run-ignored all
//!
//! `CRAMPET_E2E_DEVICE_ID` (a UDID) picks the simulator.
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use crampet_device::DeviceId;
use crampet_engine::session_event::SessionEvent;
use crampet_engine::session_event::{AuthoringState, FlowRecord, PlanRecord};
use crampet_engine::{AuthoringReply, AuthoringRequest, Engine, EngineConfiguration, RunRequest};

use crampet_execution::RunResultStatus;
use crampet_projects::Project;

use crate::fixture::{self, repo};

/// What a hurried reviewer answers to `event`; `plan` is the last one shown.
fn reply_to(event: &SessionEvent, plan: &mut Option<PlanRecord>) -> Option<AuthoringReply> {
    match event {
        SessionEvent::PlanProposed { plan: proposed } => {
            *plan = Some(proposed.clone());
            None
        }
        SessionEvent::PlanEdited { plan: edited } => {
            *plan = Some(edited.clone());
            Some(AuthoringReply::ApprovePlan)
        }
        SessionEvent::AuthoringStateChanged { state, .. } => match state {
            AuthoringState::AwaitingPlanReview => Some(review(plan.as_ref())),
            AuthoringState::NeedsInput => {
                Some(AuthoringReply::answer("Go ahead as you think best"))
            }
            AuthoringState::AwaitingReview => Some(AuthoringReply::ApproveRecording),
            AuthoringState::AwaitingSave => Some(AuthoringReply::Save),
            _ => None,
        },
        _ => None,
    }
}

/// Approves the plan, or answers its questions first.
fn review(plan: Option<&PlanRecord>) -> AuthoringReply {
    match plan {
        Some(plan) if plan.questions.iter().any(|q| q.answer.is_none()) => {
            let answers: HashMap<String, String> = plan
                .questions
                .iter()
                .map(|q| (q.text.clone(), "Use the defaults".to_owned()))
                .collect();
            AuthoringReply::EditPlan(plan.answering(&answers))
        }
        _ => AuthoringReply::ApprovePlan,
    }
}

/// Runs the flow as `crampet run` would.
async fn run(engine: &Engine, project: &Project, request: RunRequest) -> Option<FlowRecord> {
    let run = engine.start_run(project, request).await.unwrap();
    let mut events = engine.events(&run.session, 1).await;
    let mut result = None;
    while let Some(entry) = events.next().await {
        if let SessionEvent::RunFlowFinished { result: finished } = entry.unwrap().event {
            result = Some(finished);
        }
    }
    result
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator and claude: CRAMPET_E2E=1"]
async fn authors_a_flow_that_then_runs() {
    if std::env::var("CRAMPET_E2E").as_deref() != Ok("1") {
        return;
    }
    // Given the fixture's project and its test user
    let device = std::env::var("CRAMPET_E2E_DEVICE_ID")
        .ok()
        .map(DeviceId::new);
    let mut environment: BTreeMap<String, String> = std::env::vars().collect();
    for (name, value) in [
        ("TEST_USER_EMAIL", "qa@example.com"),
        ("SECRET_TEST_USER_PASSWORD", "e2e-password"),
    ] {
        environment.insert(name.to_owned(), value.to_owned());
    }
    let store = repo().join(".build/e2e-rust");
    let engine = Engine::new(EngineConfiguration::new(store, environment));
    let project = engine.open_project(&fixture::project()).await.unwrap();

    // When a flow is authored from its intent, each prompt answered
    let arguments = ["-crampetSkipLogin", "-crampetDisableAnimations"];
    let request = AuthoringRequest {
        environment: Some("local".to_owned()),
        device: device.clone(),
        launch_arguments: arguments.map(str::to_owned).to_vec(),
        ..AuthoringRequest::new("Open the account details sheet from Home, then close it")
    };
    let handle = engine.start_authoring(&project, request).await.unwrap();
    let session = handle.session;
    let mut last = None;
    let mut plan = None;
    let mut events = engine.events(&session, 1).await;
    let followed = tokio::time::timeout(Duration::from_mins(30), async {
        while let Some(entry) = events.next().await {
            let entry = entry.unwrap();
            println!("▸ {} {:?}", entry.seq, entry.event);
            if let Some(reply) = reply_to(&entry.event, &mut plan) {
                engine.reply(&session, reply).await.unwrap();
            }
            last = Some(entry.event);
        }
    })
    .await;
    if followed.is_err() {
        engine.cancel(&session).await;
        panic!("The session took more than 30 minutes");
    }

    // Then it's saved
    let done = SessionEvent::AuthoringStateChanged {
        state: AuthoringState::Done,
        error: None,
    };
    assert_eq!(last, Some(done));

    // And it passes, without an agent
    let request = RunRequest {
        flows: vec![handle.flow_id],
        environment: Some("local".to_owned()),
        device,
        ..RunRequest::default()
    };
    let result = run(&engine, &project, request).await;
    let status = result.as_ref().map(|result| result.status);
    assert_eq!(status, Some(RunResultStatus::Passed), "{result:?}");
}
