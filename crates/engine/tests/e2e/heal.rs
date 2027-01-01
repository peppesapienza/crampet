//! Heal sessions on the fixture with the real `claude` (the user's own login, under a dollar) and
//! a simulator: a drifted flow goes from a failed run to a stored proposal, and a crash is a
//! regression with no agent. It works on a copy of the fixture.
//!
//!     CRAMPET_E2E=1 CRAMPET_E2E_DEVICE_ID=<udid> cargo nextest run -p crampet-engine \
//!         --test e2e heal:: --run-ignored all --no-capture
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use crampet_device::DeviceId;
use crampet_engine::session_event::{HealClass, HealState, SessionEvent};
use crampet_engine::{Engine, EngineConfiguration, HealRequest, RunRequest};
use crampet_projects::Project;

use crate::fixture::{self, repo};
use crate::variant::build_as;

/// The flow that meets `drift-interstitial`: a cover after sign-in hides the tabs.
const DRIFTED: &str = "auth.sign-in-open-settings";

/// Opens the screen `bug-crash-settings` crashes on.
const CRASHING: &str = "crampet: 0
id: settings.about
name: Open About
intent: Open the About screen from Settings
preconditions:
  launchApp:
    clearState: true
    arguments: [\"-crampetSkipLogin\", \"-crampetDisableAnimations\"]
steps:
  - id: s1
    intent: Open the Settings tab
    tapOn:
      selector: { role: tab, label: \"Settings\" }
  - id: s2
    intent: Open the About screen
    tapOn:
      selector: { label: \"About (UIKit)\" }
  - id: s3
    intent: The About screen is shown
    assertVisible:
      selector: { id: \"uikit.label\" }
    locked: true
";

/// A copy of the fixture with the crashing flow and a low budget for the Healer. The app is
/// built as a variant only once a flow runs: nothing in the project names it.
fn fixture_copy() -> PathBuf {
    let root = fixture::project();
    let flows = root.join(".crampet/flows");
    fs::create_dir_all(flows.join("settings")).unwrap();
    fs::write(flows.join("settings/about.flow.yaml"), CRASHING).unwrap();
    let config = root.join(".crampet/crampet.yaml");
    let mut yaml = fs::read_to_string(&config).unwrap();
    yaml.push_str("agents:\n  healer: { budget: { maxUsd: 1 } }\n");
    fs::write(config, yaml).unwrap();
    root
}

/// Builds the app as `variant`, runs `flow` and returns its failure to heal.
async fn failure(
    engine: &Engine,
    project: &Project,
    device: &DeviceId,
    variant: &str,
    flow: &str,
) -> HealRequest {
    build_as(&project.root, variant);
    let run = engine
        .start_run(
            project,
            RunRequest {
                flows: vec![flow.into()],
                environment: Some("local".to_owned()),
                device: Some(device.clone()),
                ..RunRequest::default()
            },
        )
        .await
        .unwrap();
    engine
        .events(&run.session, 1)
        .await
        .collect()
        .await
        .unwrap();
    let mut requests = engine.heal_requests(project, &run.run).await.unwrap();
    let mut request = requests.pop().unwrap_or_else(|| panic!("{flow} passed"));
    request.device = Some(device.clone());
    request
}

/// Heals to the end, printing what the session logged and how long it took.
async fn healed(
    engine: &Engine,
    project: &Project,
    request: HealRequest,
) -> (crampet_primitives::SessionId, Vec<SessionEvent>) {
    let started = Instant::now();
    let heal = engine.start_heal(project, request).await.unwrap();
    let mut events = Vec::new();
    let mut stream = engine.events(&heal.session, 1).await;
    while let Some(entry) = stream.next().await {
        let entry = entry.unwrap();
        println!("▸ {} {:?}", entry.seq, entry.event);
        events.push(entry.event);
    }
    println!(
        "▸ {} ended in {:.0} s",
        heal.session,
        started.elapsed().as_secs_f64()
    );
    (heal.session, events)
}

fn state(events: &[SessionEvent]) -> Option<HealState> {
    events.iter().rev().find_map(|event| match event {
        SessionEvent::HealStateChanged { state, .. } => Some(*state),
        _ => None,
    })
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator and claude: CRAMPET_E2E=1"]
async fn a_drift_is_healed_and_a_crash_is_called_a_regression() {
    if std::env::var("CRAMPET_E2E").as_deref() != Ok("1") {
        return;
    }
    // Given a flow for a screen that drifted and one for a screen that crashes
    let device = DeviceId::new(std::env::var("CRAMPET_E2E_DEVICE_ID").unwrap());
    let root = fixture_copy();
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
    // When the crash is healed: first, so it can't lean on an agent already made
    let crashed = failure(
        &engine,
        &project,
        &device,
        "bug-crash-settings",
        "settings.about",
    )
    .await;
    let (_, crash) = healed(&engine, &project, crashed).await;

    // Then the rules alone call it a regression
    assert_eq!(state(&crash), Some(HealState::SuspectedRegression));
    assert!(crash.contains(&SessionEvent::HealClassified {
        class: HealClass::Regression
    }));
    assert!(
        !crash
            .iter()
            .any(|event| matches!(event, SessionEvent::AgentStarted { .. }))
    );

    // When the drift is healed
    let drifted = failure(&engine, &project, &device, "drift-interstitial", DRIFTED).await;
    let (session, drift) = healed(&engine, &project, drifted).await;

    // Then a repair is proposed
    assert_eq!(state(&drift), Some(HealState::Proposed));
    let detail = engine.heal(&project, &session).await.unwrap();
    let proposal = detail.proposal.unwrap();
    for repair in proposal.repairs.iter() {
        println!("▸ reason: {}", repair.reason);
        println!("▸ patched:\n{}", repair.patch.patched.yaml());
    }
    println!("▸ cost: ${:.2}", proposal.cost_usd);
}
