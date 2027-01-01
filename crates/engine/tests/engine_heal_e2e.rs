//! Heal sessions on the fixture with the real `claude` (the user's own login, under a dollar) and
//! a simulator: a drifted flow goes from a failed run to a stored proposal, and a crash is a
//! regression with no agent. It works on a copy of the fixture.
//!
//!     CRAMPET_E2E=1 CRAMPET_E2E_DEVICE_ID=<udid> cargo nextest run -p crampet-engine \
//!         --test engine_heal_e2e --run-ignored all --no-capture
#![cfg(target_os = "macos")]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use crampet_device::DeviceId;
use crampet_engine::session_event::{HealClass, HealState, SessionEvent};
use crampet_engine::{Engine, EngineConfiguration, HealRequest, RunRequest};
use crampet_projects::Project;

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
    arguments: [\"-crampetSkipLogin\", \"-crampetDisableAnimations\", \"-crampetVariant\", \
\"bug-crash-settings\"]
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

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A copy of the fixture with the drifted flow run against its variant, the crashing flow, and
/// a low budget for the Healer.
fn fixture_copy() -> PathBuf {
    let root = std::env::temp_dir().join(format!("crampet-heal-e2e-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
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
    let flows = root.join(".crampet/flows");
    let drifted = flows.join("auth/sign-in-open-settings.flow.yaml");
    let text = fs::read_to_string(&drifted).unwrap();
    let varied = text.replace(
        "\"-crampetDisableAnimations\"]",
        "\"-crampetDisableAnimations\", \"-crampetVariant\", \"drift-interstitial\"]",
    );
    assert_ne!(varied, text);
    fs::write(drifted, varied).unwrap();
    fs::create_dir_all(flows.join("settings")).unwrap();
    fs::write(flows.join("settings/about.flow.yaml"), CRASHING).unwrap();
    let config = root.join(".crampet/crampet.yaml");
    let mut yaml = fs::read_to_string(&config).unwrap();
    yaml.push_str("agents:\n  healer: { budget: { maxUsd: 1 } }\n");
    fs::write(config, yaml).unwrap();
    root
}

/// Runs the two flows and returns what there is to heal.
async fn failures(engine: &Engine, project: &Project, device: &DeviceId) -> Vec<HealRequest> {
    let run = engine
        .start_run(
            project,
            RunRequest {
                flows: vec![DRIFTED.into(), "settings.about".into()],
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
    for request in &mut requests {
        request.device = Some(device.clone());
    }
    requests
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
async fn heals_a_drift_and_calls_a_crash_a_regression() {
    if std::env::var("CRAMPET_E2E").as_deref() != Ok("1") {
        return;
    }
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
    let requests = failures(&engine, &project, &device).await;
    let cause = |flow: &str| {
        let found = requests.iter().find(|r| r.cause.failed_flow.0 == flow);
        found.cloned().unwrap_or_else(|| panic!("{flow} passed"))
    };

    // The rules decide this one: first, so it can't lean on an agent already made.
    let (_, crash) = healed(&engine, &project, cause("settings.about")).await;
    assert_eq!(state(&crash), Some(HealState::SuspectedRegression));
    assert!(crash.contains(&SessionEvent::HealClassified {
        class: HealClass::Regression
    }));
    assert!(
        !crash
            .iter()
            .any(|event| matches!(event, SessionEvent::AgentStarted { .. }))
    );

    let (session, drift) = healed(&engine, &project, cause(DRIFTED)).await;
    assert_eq!(state(&drift), Some(HealState::Proposed));
    let detail = engine.heal(&project, &session).await.unwrap();
    let proposal = detail.proposal.unwrap();
    for repair in proposal.repairs.iter() {
        println!("▸ reason: {}", repair.reason);
        println!("▸ patched:\n{}", repair.patch.patched.yaml());
    }
    println!("▸ cost: ${:.2}", proposal.cost_usd);
}
